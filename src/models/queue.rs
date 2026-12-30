use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{ConversionReport, SourceInfo, Stage};
use crate::errors::ConvertError;

pub type ItemId = u64;

#[derive(Clone, Debug)]
pub enum ItemStatus {
    Ready,
    Waiting,
    Converting(Stage),
    Completed(Arc<ConversionReport>),
    Failed(Arc<ConvertError>),
    Cancelled,
}

impl ItemStatus {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Waiting | Self::Converting(_))
    }
}

#[derive(Clone, Debug)]
pub struct QueueItem {
    pub id: ItemId,
    pub path: PathBuf,
    pub info: Option<SourceInfo>,
    pub status: ItemStatus,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QueueStatistics {
    pub total: usize,
    pub selected: usize,
    pub completed: usize,
    pub failed: usize,
    pub original_bytes: u64,
    pub output_bytes: u64,
}

impl QueueStatistics {
    pub fn savings_ratio(&self) -> Option<f64> {
        savings_ratio(self.original_bytes, self.output_bytes)
    }
}

pub fn savings_ratio(original: u64, output: u64) -> Option<f64> {
    (original > 0).then(|| 1.0 - output as f64 / original as f64)
}

#[derive(Debug, Default)]
pub struct Queue {
    items: Vec<QueueItem>,
    known_paths: HashSet<PathBuf>,
    next_id: ItemId,
}

impl Queue {
    pub fn items(&self) -> &[QueueItem] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&QueueItem> {
        self.items.get(index)
    }

    pub fn find(&self, id: ItemId) -> Option<(usize, &QueueItem)> {
        let index = self.index_of(id)?;
        Some((index, &self.items[index]))
    }

    pub fn push(
        &mut self,
        path: PathBuf,
        source: Result<SourceInfo, ConvertError>,
    ) -> Option<usize> {
        if !self.known_paths.insert(path_key(&path)) {
            return None;
        }
        let (info, status) = match source {
            Ok(info) => (Some(info), ItemStatus::Ready),
            Err(error) => (None, ItemStatus::Failed(Arc::new(error))),
        };
        self.items.push(QueueItem {
            id: self.next_id,
            path,
            info,
            status,
            selected: false,
        });
        self.next_id += 1;
        Some(self.items.len() - 1)
    }

    pub fn remove(&mut self, id: ItemId) -> Option<usize> {
        let index = self.index_of(id)?;
        if self.items[index].status.is_active() {
            return None;
        }
        let item = self.items.remove(index);
        self.known_paths.remove(&path_key(&item.path));
        Some(index)
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.known_paths.clear();
    }

    pub fn set_status(&mut self, id: ItemId, status: ItemStatus) -> Option<usize> {
        let index = self.index_of(id)?;
        self.items[index].status = status;
        Some(index)
    }

    pub fn set_selected(&mut self, index: usize, selected: bool) {
        if let Some(item) = self.items.get_mut(index) {
            item.selected = selected;
        }
    }

    pub fn set_all_selected(&mut self, selected: bool) {
        for item in &mut self.items {
            item.selected = selected;
        }
    }

    pub fn select_range(&mut self, first: usize, last: usize) {
        let (first, last) = (first.min(last), first.max(last));
        for (index, item) in self.items.iter_mut().enumerate() {
            item.selected = (first..=last).contains(&index);
        }
    }

    pub fn selected_ids(&self) -> Vec<ItemId> {
        self.ids_where(|item| item.selected)
    }

    pub fn failed_ids(&self) -> Vec<ItemId> {
        self.ids_where(|item| matches!(item.status, ItemStatus::Failed(_)))
    }

    pub fn all_ids(&self) -> Vec<ItemId> {
        self.ids_where(|_| true)
    }

    pub fn remaining_ids(&self) -> Vec<ItemId> {
        self.ids_where(|item| !matches!(item.status, ItemStatus::Completed(_)))
    }

    pub fn statistics(&self) -> QueueStatistics {
        let mut statistics = QueueStatistics {
            total: self.items.len(),
            ..QueueStatistics::default()
        };
        for item in &self.items {
            statistics.selected += usize::from(item.selected);
            match &item.status {
                ItemStatus::Completed(report) => {
                    statistics.completed += 1;
                    statistics.original_bytes += report.original_size;
                    statistics.output_bytes += report.output_size;
                }
                ItemStatus::Failed(_) => statistics.failed += 1,
                _ => {}
            }
        }
        statistics
    }

    fn index_of(&self, id: ItemId) -> Option<usize> {
        self.items.binary_search_by_key(&id, |item| item.id).ok()
    }

    fn ids_where(&self, predicate: impl Fn(&QueueItem) -> bool) -> Vec<ItemId> {
        self.items
            .iter()
            .filter(|item| predicate(item))
            .map(|item| item.id)
            .collect()
    }
}

fn path_key(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}
