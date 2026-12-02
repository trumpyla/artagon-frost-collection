//! Optional bounded Kani proofs for `frost-buf`. Normal tests only type-check
//! and exercise the property helpers; they are not a substitute for a
//! successful `cargo kani`.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(any(kani, test))]
mod checks {
    use core::cell::Cell;
    use frost_buf::InlineBuf;

    pub(super) fn inline_transitions(actions: [u8; 5], values: [u8; 5]) {
        let mut buffer = InlineBuf::<u8, 3>::new();
        let mut reference = [0; 3];
        let mut len = 0;
        for step in 0..5 {
            match actions[step] & 3 {
                0 => {
                    let result = buffer.try_push(values[step]);
                    if len == 3 {
                        assert_eq!(result, Err(values[step]));
                    } else {
                        assert_eq!(result, Ok(()));
                        reference[len] = values[step];
                        len += 1;
                    }
                }
                1 => {
                    let popped = buffer.pop();
                    if len == 0 {
                        assert_eq!(popped, None);
                    } else {
                        len -= 1;
                        assert_eq!(popped, Some(reference[len]));
                    }
                }
                2 => {
                    let requested = usize::from(values[step] & 3);
                    buffer.truncate(requested);
                    len = len.min(requested);
                }
                3 => {
                    if len != 0 {
                        buffer.as_mut_slice()[0] = values[step];
                        reference[0] = values[step];
                    }
                }
                _ => unreachable!(),
            }
            assert_eq!(buffer.len(), len);
            assert_eq!(buffer.is_full(), len == 3);
            assert_eq!(buffer.as_slice(), &reference[..len]);
        }
    }

    struct Token<'a> {
        index: usize,
        drops: &'a [Cell<u8>; 3],
    }

    impl Drop for Token<'_> {
        fn drop(&mut self) {
            let slot = &self.drops[self.index];
            assert_eq!(slot.get(), 0, "double destruction");
            slot.set(1);
        }
    }

    pub(super) fn inline_ownership(len: usize, consumed: usize, directions: u8, heap: bool) {
        assert!(len <= 3 && consumed <= 3);
        let drops = [const { Cell::new(0) }; 3];
        let mut buffer = InlineBuf::<_, 3>::new();
        for index in 0..len {
            buffer.push(Token {
                index,
                drops: &drops,
            });
        }
        if heap {
            let values = buffer.take_into_vec(len);
            assert_eq!(buffer.len(), 0);
            assert_eq!(values.len(), len);
            for (index, token) in values.iter().enumerate() {
                assert_eq!(token.index, index);
            }
            drop(values);
        } else {
            let mut iter = buffer.take_iter();
            assert_eq!(buffer.len(), 0);
            assert_eq!(iter.as_slice().len(), len);
            for step in 0..consumed {
                if directions & (1 << step) == 0 {
                    drop(iter.next());
                } else {
                    drop(iter.next_back());
                }
            }
            drop(iter);
        }
        drop(buffer);
        for (index, count) in drops.iter().enumerate() {
            assert_eq!(count.get(), u8::from(index < len));
        }
    }

    pub(super) fn zero_capacity() {
        let mut buffer = InlineBuf::<u8, 0>::new();
        assert_eq!(buffer.try_push(7), Err(7));
        assert_eq!(buffer.pop(), None);
        assert!(buffer.as_slice().is_empty());
        assert_eq!(buffer.take_iter().next(), None);
        assert!(buffer.take_into_vec(0).is_empty());
    }
}

#[cfg(kani)]
mod proofs {
    use super::checks;

    #[kani::proof]
    #[kani::unwind(16)]
    fn inline_prefix_preserved() {
        checks::inline_transitions(kani::any(), kani::any());
    }

    #[kani::proof]
    #[kani::unwind(16)]
    fn inline_transfer_drops_each_owner_once() {
        let len: usize = kani::any();
        let consumed: usize = kani::any();
        kani::assume(len <= 3 && consumed <= 3);
        checks::inline_ownership(len, consumed, kani::any(), kani::any());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn inline_zero_capacity() {
        checks::zero_capacity();
    }
}

#[cfg(test)]
mod tests {
    use super::checks;

    #[test]
    fn inline_property_helpers_execute_against_production_code() {
        for len in 0..=3 {
            for consumed in 0..=3 {
                for directions in 0..8 {
                    checks::inline_ownership(len, consumed, directions, false);
                    checks::inline_ownership(len, consumed, directions, true);
                }
            }
        }
        checks::zero_capacity();
        for mut trace in 0..4_usize.pow(5) {
            let actions = core::array::from_fn(|_| {
                let action = (trace % 4) as u8;
                trace /= 4;
                action
            });
            checks::inline_transitions(actions, [1, 2, 3, 4, 5]);
        }
    }
}
