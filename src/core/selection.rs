#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionGesture {
    Replace,
    Toggle,
    Extend,
}

pub fn gesture_from_modifiers(shift_held: bool, toggle_held: bool) -> SelectionGesture {
    if shift_held {
        SelectionGesture::Extend
    } else if toggle_held {
        SelectionGesture::Toggle
    } else {
        SelectionGesture::Replace
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcessSelection {
    pub keys: Vec<u64>,
    pub anchor: Option<u64>,
    pub focused: Option<u64>,
}

impl ProcessSelection {
    pub fn contains(&self, key: u64) -> bool {
        self.keys.contains(&key)
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn focused(&self) -> Option<u64> {
        self.focused
    }

    pub fn focus(&mut self, key: u64) {
        self.focused = Some(key);
    }

    pub fn apply(&mut self, visible_keys: &[u64], clicked: u64, gesture: SelectionGesture) {
        match gesture {
            SelectionGesture::Replace => {
                self.keys.clear();
                self.keys.push(clicked);
                self.anchor = Some(clicked);
                self.focused = Some(clicked);
            }
            SelectionGesture::Toggle => {
                if let Some(index) = self.keys.iter().position(|key| *key == clicked) {
                    self.keys.remove(index);
                } else {
                    self.keys.push(clicked);
                }
                self.anchor = Some(clicked);
                self.focused = Some(clicked);
            }
            SelectionGesture::Extend => {
                let anchor = self.anchor.unwrap_or(clicked);
                let start = visible_keys.iter().position(|key| *key == anchor);
                let end = visible_keys.iter().position(|key| *key == clicked);
                if let (Some(start), Some(end)) = (start, end) {
                    let (from, to) = if start <= end {
                        (start, end)
                    } else {
                        (end, start)
                    };
                    self.keys = visible_keys[from..=to].to_vec();
                } else {
                    self.keys = vec![clicked];
                }
                self.focused = Some(clicked);
                if self.anchor.is_none() {
                    self.anchor = Some(clicked);
                }
            }
        }
    }

    pub fn select_visible(&mut self, visible_keys: &[u64]) {
        self.keys = visible_keys.to_vec();
        self.anchor = visible_keys.first().copied();
        self.focused = visible_keys.last().copied();
    }

    pub fn clear(&mut self) {
        self.keys.clear();
        self.anchor = None;
        self.focused = None;
    }

    pub fn retain_live(&mut self, live_keys: &[u64]) {
        self.keys.retain(|key| live_keys.contains(key));
        if self
            .anchor
            .is_some_and(|anchor| !live_keys.contains(&anchor))
        {
            self.anchor = self.keys.first().copied();
        }
        if self
            .focused
            .is_some_and(|focused| !live_keys.contains(&focused))
        {
            self.focused = self.keys.last().copied();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_toggle_and_range_follow_the_visible_order() {
        let visible = [1, 2, 3, 4];
        let mut selection = ProcessSelection::default();
        selection.apply(&visible, 2, SelectionGesture::Replace);
        assert_eq!(selection.keys, vec![2]);
        selection.apply(&visible, 4, SelectionGesture::Toggle);
        assert_eq!(selection.keys, vec![2, 4]);
        selection.apply(&visible, 2, SelectionGesture::Toggle);
        assert_eq!(selection.keys, vec![4]);
        selection.apply(&visible, 1, SelectionGesture::Replace);
        selection.apply(&visible, 3, SelectionGesture::Extend);
        assert_eq!(selection.keys, vec![1, 2, 3]);
        assert_eq!(selection.anchor, Some(1));
        assert_eq!(selection.focused(), Some(3));
    }

    #[test]
    fn shift_without_anchor_selects_only_the_clicked_row() {
        let mut selection = ProcessSelection::default();
        selection.apply(&[8, 9], 9, SelectionGesture::Extend);
        assert_eq!(selection.keys, vec![9]);
    }

    #[test]
    fn select_visible_and_retain_live_drop_rows_that_left_the_list() {
        let mut selection = ProcessSelection::default();
        selection.select_visible(&[4, 5, 6]);
        assert_eq!(selection.len(), 3);
        selection.retain_live(&[5]);
        assert_eq!(selection.keys, vec![5]);
        assert_eq!(selection.focused(), Some(5));
        selection.clear();
        assert!(selection.keys.is_empty());
        assert_eq!(selection.focused(), None);
    }

    #[test]
    fn modifiers_map_to_gestures() {
        assert_eq!(gesture_from_modifiers(true, true), SelectionGesture::Extend);
        assert_eq!(
            gesture_from_modifiers(false, true),
            SelectionGesture::Toggle
        );
        assert_eq!(
            gesture_from_modifiers(false, false),
            SelectionGesture::Replace
        );
    }
}
