//! Safe (`#![forbid(unsafe_code)]`) ownership, panic-unwind, alignment, and
//! ZST tests exercising `frost-buf`'s public `InlineBuf` and `InlineIntoIter`
//! API directly.
#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use frost_buf::InlineBuf;

#[derive(Debug)]
struct Counted {
    drops: Rc<Cell<usize>>,
    clones_left: Rc<Cell<usize>>,
}

impl Clone for Counted {
    fn clone(&self) -> Self {
        let left = self.clones_left.get();
        assert!(left > 0, "clone budget exhausted");
        self.clones_left.set(left - 1);
        Self {
            drops: Rc::clone(&self.drops),
            clones_left: Rc::clone(&self.clones_left),
        }
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

fn make(n: usize, budget: usize) -> (Vec<Counted>, Rc<Cell<usize>>) {
    let drops = Rc::new(Cell::new(0));
    let clones_left = Rc::new(Cell::new(budget));
    let v = (0..n)
        .map(|_| Counted {
            drops: Rc::clone(&drops),
            clones_left: Rc::clone(&clones_left),
        })
        .collect();
    (v, drops)
}

#[test]
fn push_pop_truncate_and_debug_preserve_prefix() {
    let mut buf: InlineBuf<u32, 3> = InlineBuf::default();
    assert!(buf.is_empty());
    assert!(!buf.is_full());
    assert_eq!(buf.pop(), None);

    assert_eq!(buf.try_push(10), Ok(()));
    assert_eq!(buf.try_push(20), Ok(()));
    assert_eq!(buf.try_push(30), Ok(()));
    assert_eq!(buf.try_push(40), Err(40));
    assert!(buf.is_full());
    assert_eq!(buf.as_slice(), &[10, 20, 30]);
    assert_eq!(format!("{buf:?}"), "[10, 20, 30]");

    buf.as_mut_slice()[1] = 25;
    assert_eq!(buf.pop(), Some(30));
    assert_eq!(buf.as_slice(), &[10, 25]);
    buf.truncate(1);
    assert_eq!(buf.as_slice(), &[10]);
    buf.truncate(5);
    assert_eq!(buf.as_slice(), &[10]);
}

#[test]
fn take_into_vec_and_take_iter_drop_each_owner_once() {
    let (items, drops) = make(4, 0);
    let mut buf: InlineBuf<Counted, 4> = items.into_iter().collect();
    assert_eq!(drops.get(), 0);
    let vec = buf.take_into_vec(8);
    assert!(buf.is_empty());
    assert!(vec.capacity() >= 8);
    assert_eq!(vec.len(), 4);
    assert_eq!(drops.get(), 0);
    drop(buf);
    assert_eq!(drops.get(), 0);
    drop(vec);
    assert_eq!(drops.get(), 4);

    let (items, drops) = make(4, 0);
    let mut buf: InlineBuf<Counted, 4> = items.into_iter().collect();
    let mut iter = buf.take_iter();
    assert!(buf.is_empty());
    assert!(iter.first_mut().is_some());
    assert_eq!(iter.len(), 4);
    assert_eq!(iter.as_slice().len(), 4);
    drop(iter.next());
    drop(iter.next_back());
    assert_eq!(drops.get(), 2);
    drop(iter);
    assert_eq!(drops.get(), 4);
    drop(buf);
    assert_eq!(drops.get(), 4);
}

#[test]
fn panicking_clone_and_destructor_unwind_without_double_drop() {
    struct PanicDrop {
        id: usize,
        dropped: Rc<RefCell<Vec<usize>>>,
    }

    impl Drop for PanicDrop {
        fn drop(&mut self) {
            self.dropped.borrow_mut().push(self.id);
            assert_ne!(self.id, 1, "destructor boom");
        }
    }

    let (items, drops) = make(4, 2);
    let buf: InlineBuf<Counted, 4> = items.into_iter().collect();
    let result = catch_unwind(AssertUnwindSafe(|| buf.clone()));
    assert!(result.is_err());
    assert_eq!(drops.get(), 2);
    drop(buf);
    assert_eq!(drops.get(), 6);

    let dropped = Rc::new(RefCell::new(Vec::new()));
    let mut buf: InlineBuf<PanicDrop, 3> = (0..3)
        .map(|id| PanicDrop {
            id,
            dropped: Rc::clone(&dropped),
        })
        .collect();
    let mut iter = buf.take_iter();
    let _ = iter.next();
    let result = catch_unwind(AssertUnwindSafe(|| drop(iter)));
    assert!(result.is_err());
    let mut seen = dropped.borrow().clone();
    seen.sort_unstable();
    assert_eq!(seen, [0, 1, 2]);
}

#[test]
fn zero_sized_zero_capacity_and_over_aligned() {
    #[repr(align(256))]
    struct Aligned(String);

    thread_local! {
        static ZST_DROPS: Cell<usize> = const { Cell::new(0) };
    }
    struct Zst;
    impl Drop for Zst {
        fn drop(&mut self) {
            ZST_DROPS.with(|c| c.set(c.get() + 1));
        }
    }

    let mut aligned: InlineBuf<Aligned, 2> =
        [Aligned(String::from("a")), Aligned(String::from("b"))]
            .into_iter()
            .collect();
    assert_eq!(
        aligned.as_slice().as_ptr().addr() % align_of::<Aligned>(),
        0
    );
    let vec = aligned.take_into_vec(2);
    assert_eq!(vec[0].0, "a");
    assert_eq!(vec[1].0, "b");

    let mut zero_cap: InlineBuf<String, 0> = InlineBuf::new();
    assert!(zero_cap.is_empty());
    assert!(zero_cap.is_full());
    assert_eq!(zero_cap.try_push(String::from("x")), Err(String::from("x")));
    assert_eq!(zero_cap.take_into_vec(0), Vec::<String>::new());
    assert_eq!(zero_cap.take_iter().next(), None);

    ZST_DROPS.with(|c| c.set(0));
    let mut z: InlineBuf<Zst, 3> = (0..3).map(|_| Zst).collect();
    let mut it = z.take_iter();
    drop(it.next());
    drop(it.next_back());
    drop(it);
    drop(z);
    assert_eq!(ZST_DROPS.with(Cell::get), 3);
}

#[derive(Debug)]
struct Tracked {
    id: usize,
    drops: Rc<RefCell<Vec<usize>>>,
}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.drops.borrow_mut().push(self.id);
    }
}

fn make_tracked(n: usize) -> (Vec<Tracked>, Rc<RefCell<Vec<usize>>>) {
    let drops = Rc::new(RefCell::new(Vec::new()));
    let items = (0..n)
        .map(|id| Tracked {
            id,
            drops: Rc::clone(&drops),
        })
        .collect();
    (items, drops)
}

#[test]
fn panicking_push_overflow_preserves_prefix_and_drops_once() {
    // N == 0: pushing the 1st element panics and drops only that element once.
    let (mut items, drops) = make_tracked(1);
    let mut zero_buf: InlineBuf<Tracked, 0> = InlineBuf::new();
    let overflow = items.remove(0);
    let result = catch_unwind(AssertUnwindSafe(|| zero_buf.push(overflow)));
    assert!(result.is_err());
    assert!(zero_buf.is_empty());
    assert_eq!(*drops.borrow(), [0]);
    drop(zero_buf);
    assert_eq!(*drops.borrow(), [0]);

    // N > 0: filling N elements and pushing the (N + 1)-th panics, dropping
    // the overflowing element once while leaving the N prefix elements intact.
    let (mut items, drops) = make_tracked(4);
    let mut buf: InlineBuf<Tracked, 3> = InlineBuf::new();
    let overflow = items.pop().expect("fourth element");
    for item in items {
        buf.push(item);
    }
    assert!(buf.is_full());
    assert!(drops.borrow().is_empty());

    let result = catch_unwind(AssertUnwindSafe(|| buf.push(overflow)));
    assert!(result.is_err());
    assert_eq!(buf.len(), 3);
    assert_eq!(
        buf.as_slice().iter().map(|t| t.id).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert_eq!(*drops.borrow(), [3]);

    drop(buf);
    let mut seen = drops.borrow().clone();
    seen.sort_unstable();
    assert_eq!(seen, [0, 1, 2, 3]);
}

#[test]
fn panicking_from_iterator_overflow_drops_every_element_once() {
    // N == 0: collecting N + 1 (and N + 3) items panics and drops every item once.
    for count in [1, 3] {
        let (items, drops) = make_tracked(count);
        let result = catch_unwind(AssertUnwindSafe(|| {
            items.into_iter().collect::<InlineBuf<Tracked, 0>>()
        }));
        assert!(result.is_err());
        let mut seen = drops.borrow().clone();
        seen.sort_unstable();
        assert_eq!(seen, (0..count).collect::<Vec<_>>());
    }

    // N > 0: collecting N + 1 (and N + 3) items panics during the (N + 1)-th
    // push and unwinds, dropping all N prior items, the overflowing item, and
    // any remaining iterator items exactly once each.
    for count in [4, 6] {
        let (items, drops) = make_tracked(count);
        let result = catch_unwind(AssertUnwindSafe(|| {
            items.into_iter().collect::<InlineBuf<Tracked, 3>>()
        }));
        assert!(result.is_err());
        let mut seen = drops.borrow().clone();
        seen.sort_unstable();
        assert_eq!(seen, (0..count).collect::<Vec<_>>());
    }
}
