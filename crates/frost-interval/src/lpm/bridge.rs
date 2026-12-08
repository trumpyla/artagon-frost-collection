use alloc::vec::Vec;

use crate::{FrozenIntervalMap, FrozenIntervalSet, Interval, IntervalKey};

use super::{BitPrefix, FrozenLpmMap, FrozenLpmSet, prefix::last_bits};

impl<P: BitPrefix, T: Clone + Eq> FrozenLpmMap<P, T>
where
    P::Addr: IntervalKey,
{
    /// Flattens the address lookup function into coalesced disjoint runs.
    ///
    /// Visits the Patricia tree in address order. Each node emits at most
    /// three gaps around child spans, with the nearest active rule as owner.
    #[must_use]
    pub fn compile_to_interval_map(&self) -> FrozenIntervalMap<P::Addr, T> {
        let mut runs = Vec::new();
        if !self.nodes.is_empty() {
            self.visit(0, None, &mut |lo, hi, value| {
                runs.push((
                    Interval::closed(P::addr_from_bits(lo), P::addr_from_bits(hi)),
                    value.clone(),
                ));
            });
        }
        // The disjoint constructor receives already sorted, disjoint input.
        // Its sort is linear on sorted input and it coalesces equal neighbors.
        FrozenIntervalMap::try_from_disjoint(runs)
            .unwrap_or_else(|_| unreachable!("Patricia sweep emits disjoint runs"))
    }

    fn visit<'a>(
        &'a self,
        index: usize,
        inherited: Option<&'a T>,
        emit: &mut impl FnMut(u128, u128, &'a T),
    ) {
        let node = &self.nodes[index];
        let value = self.entry(node).map(|(_, value)| value).or(inherited);
        let lo = node.prefix.network_bits();
        let hi = last_bits(node.prefix);
        let mut cursor = lo;
        let mut child = index + 1;
        while child < node.end as usize {
            let next = &self.nodes[child];
            let child_lo = next.prefix.network_bits();
            let child_hi = last_bits(next.prefix);
            if let Some(value) = value
                && cursor < child_lo
            {
                emit(cursor, child_lo - 1, value);
            }
            self.visit(child, value, emit);
            if child_hi == hi {
                return;
            }
            cursor = child_hi + 1;
            child = next.end as usize;
        }
        if let Some(value) = value {
            emit(cursor, hi, value);
        }
    }
}

impl<P: BitPrefix> FrozenLpmSet<P>
where
    P::Addr: IntervalKey,
{
    /// Flattens address coverage into coalesced disjoint runs.
    #[must_use]
    pub fn compile_to_interval_set(&self) -> FrozenIntervalSet<P::Addr> {
        self.0.compile_to_interval_map().key_set()
    }
}
