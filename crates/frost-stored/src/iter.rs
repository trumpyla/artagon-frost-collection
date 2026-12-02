//! Crate-owned iterator types and delegation macro for stored families.

pub use frost_core::iter::{Keys, Values};

/// Define a newtype iterator delegating to `$inner`.
///
/// Flags (any order): `double` → `DoubleEndedIterator`, `exact` →
/// `ExactSizeIterator`, `clone` → `Clone`.
macro_rules! wrap_iter {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident <$($p:tt),*> ($inner:ty) -> $item:ty
        $(; $($flag:ident),*)?
    ) => {
        $(#[$meta])*
        $vis struct $name<$($p),*>(pub(crate) $inner);

        impl<$($p),*> Iterator for $name<$($p),*> {
            type Item = $item;
            #[inline]
            fn next(&mut self) -> Option<Self::Item> {
                self.0.next()
            }
            #[inline]
            fn size_hint(&self) -> (usize, Option<usize>) {
                self.0.size_hint()
            }
            #[inline]
            fn fold<B, F: FnMut(B, Self::Item) -> B>(self, init: B, f: F) -> B {
                self.0.fold(init, f)
            }
            #[inline]
            fn count(self) -> usize {
                self.0.count()
            }
            #[inline]
            fn last(self) -> Option<Self::Item> {
                self.0.last()
            }
            #[inline]
            fn nth(&mut self, n: usize) -> Option<Self::Item> {
                self.0.nth(n)
            }
            #[inline]
            fn min(self) -> Option<Self::Item>
            where
                Self::Item: Ord,
            {
                self.0.min()
            }
            #[inline]
            fn max(self) -> Option<Self::Item>
            where
                Self::Item: Ord,
            {
                self.0.max()
            }
        }

        impl<$($p),*> core::iter::FusedIterator for $name<$($p),*> {}

        const _: () = {
            fn _assert_fused<$($p),*>(it: $inner) {
                fn need<I: core::iter::FusedIterator>(_: I) {}
                need(it);
            }
        };

        impl<$($p),*> core::fmt::Debug for $name<$($p),*> {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }

        $crate::iter::wrap_iter!(@flags [$($($flag),*)?] $name [$($p),*] ($inner));
    };
    (@flags [$($flag:ident),*] $name:ident $gen:tt ($inner:ty)) => {
        $( $crate::iter::wrap_iter!(@flag $flag, $name, $gen, $inner); )*
    };
    (@flag double, $name:ident, [$($p:tt)*], $inner:ty) => {
        impl<$($p)*> DoubleEndedIterator for $name<$($p)*> {
            #[inline]
            fn next_back(&mut self) -> Option<Self::Item> {
                self.0.next_back()
            }
            #[inline]
            fn rfold<B, F: FnMut(B, Self::Item) -> B>(self, init: B, f: F) -> B {
                self.0.rfold(init, f)
            }
        }
    };
    (@flag clone, $name:ident, [$($p:tt)*], $inner:ty) => {
        impl<$($p)*> Clone for $name<$($p)*> {
            fn clone(&self) -> Self {
                Self(self.0.clone())
            }
        }
    };
    (@flag exact, $name:ident, [$($p:tt)*], $inner:ty) => {
        impl<$($p)*> ExactSizeIterator for $name<$($p)*> {
            #[inline]
            fn len(&self) -> usize {
                self.0.len()
            }
        }
    };
}

pub(crate) use wrap_iter;
