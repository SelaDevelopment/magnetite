use magnetite_protocol::types::{DataValue, MetaValue};

/// Synched entity data with dirty tracking, like vanilla SynchedEntityData.
#[derive(Debug, Clone, Default)]
pub struct Meta {
    values: Vec<DataValue>,
    dirty: Vec<u8>,
}

impl Meta {
    /// Sets a value and marks it dirty when it changed.
    pub fn set(&mut self, index: u8, value: MetaValue) {
        match self.values.iter_mut().find(|v| v.index == index) {
            Some(v) if v.value == value => {}
            Some(v) => {
                v.value = value;
                self.mark(index);
            }
            None => {
                let at = self.values.partition_point(|v| v.index < index);
                self.values.insert(at, DataValue { index, value });
                self.mark(index);
            }
        }
    }

    /// Sets a value without marking it dirty, for state before the entity is tracked.
    pub fn init(&mut self, index: u8, value: MetaValue) {
        self.set(index, value);
        self.dirty.retain(|&i| i != index);
    }

    /// Sends a value again with the next changes even when it did not change.
    pub fn touch(&mut self, index: u8) {
        if self.get(index).is_some() {
            self.mark(index);
        }
    }

    fn mark(&mut self, index: u8) {
        if !self.dirty.contains(&index) {
            self.dirty.push(index);
        }
    }

    /// Current value of a slot.
    pub fn get(&self, index: u8) -> Option<&MetaValue> {
        self.values
            .iter()
            .find(|v| v.index == index)
            .map(|v| &v.value)
    }

    /// Every value set so far, sent when a player starts tracking.
    pub fn values(&self) -> &[DataValue] {
        &self.values
    }

    /// True if some value changed since the last take.
    pub fn is_dirty(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// Changed values in index order, clearing the dirty set.
    pub fn take_dirty(&mut self) -> Vec<DataValue> {
        let dirty = std::mem::take(&mut self.dirty);
        // Values are kept sorted, so filtering keeps index order.
        self.values
            .iter()
            .filter(|v| dirty.contains(&v.index))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_values_in_order() {
        let mut m = Meta::default();
        m.init(9, MetaValue::Float(10.0));
        assert!(!m.is_dirty());
        m.set(18, MetaValue::Byte(1));
        m.set(9, MetaValue::Float(9.0));
        m.set(9, MetaValue::Float(9.0));
        let d = m.take_dirty();
        assert_eq!(d.iter().map(|v| v.index).collect::<Vec<_>>(), vec![9, 18]);
        assert!(!m.is_dirty());
        assert_eq!(m.values().len(), 2);
        assert_eq!(m.get(9), Some(&MetaValue::Float(9.0)));
    }
}
