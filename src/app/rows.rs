use rastershift_core::{
    format::NumberStyle,
    models::{ConversionNote, ItemStatus, Queue, QueueItem, savings_ratio},
};
use slint::Image;

use super::choices::describe_failure;
use crate::ui::{QueueRow, QueueSummary, Strings};

pub const DETAIL_SEPARATOR: &str = "  ·  ";

pub fn build(
    item: &QueueItem,
    thumbnail: Image,
    strings: &Strings,
    numbers: NumberStyle,
) -> QueueRow {
    let mut row = QueueRow {
        name: file_name(item).into(),
        detail: detail(item, strings).into(),
        state: (&item.status).into(),
        selected: item.selected,
        thumbnail,
        ..QueueRow::default()
    };
    if let Some(info) = &item.info {
        row.dimensions = format!("{} × {}", info.width, info.height).into();
        row.size = numbers.file_size(info.file_size).into();
    }
    if let ItemStatus::Completed(report) = &item.status {
        row.size = numbers.file_size(report.original_size).into();
        row.result_size = numbers.file_size(report.output_size).into();
        row.smaller = report.output_size <= report.original_size;
        row.change = size_change(report.original_size, report.output_size, numbers).into();
    }
    row
}

pub fn summarize(queue: &Queue, numbers: NumberStyle) -> QueueSummary {
    let statistics = queue.statistics();
    let to_count = |count: usize| i32::try_from(count).unwrap_or(i32::MAX);
    QueueSummary {
        total: to_count(statistics.total),
        selected: to_count(statistics.selected),
        remaining: to_count(statistics.total - statistics.completed),
        completed: to_count(statistics.completed),
        failed: to_count(statistics.failed),
        saved_size: numbers
            .file_size(statistics.original_bytes.abs_diff(statistics.output_bytes))
            .into(),
        saved_ratio: numbers
            .percentage(statistics.savings_ratio().unwrap_or_default())
            .into(),
        smaller: statistics.output_bytes <= statistics.original_bytes,
    }
}

pub fn size_change(original: u64, output: u64, numbers: NumberStyle) -> String {
    let sign = if output <= original { "−" } else { "+" };
    savings_ratio(original, output)
        .map(|ratio| format!("{sign}{}", numbers.percentage(ratio)))
        .unwrap_or_default()
}

pub fn quality_used(quality: Option<u8>, strings: &Strings) -> Option<String> {
    quality.map(|quality| strings.invoke_quality_used(quality.into()).into())
}

pub fn describe_notes<'a>(
    notes: &'a [ConversionNote],
    strings: &'a Strings,
) -> impl Iterator<Item = String> + 'a {
    notes
        .iter()
        .map(|&note| strings.invoke_note(note.into()).into())
}

pub fn file_name(item: &QueueItem) -> String {
    item.path
        .file_name()
        .unwrap_or(item.path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn detail(item: &QueueItem, strings: &Strings) -> String {
    match &item.status {
        ItemStatus::Failed(error) => {
            let (kind, value) = describe_failure(error);
            strings.invoke_failure(kind, value.into()).into()
        }
        ItemStatus::Completed(report) => {
            let name = report.output.file_name().unwrap_or_default();
            let (limit_missed, notes): (Vec<_>, Vec<_>) = report
                .notes
                .iter()
                .partition(|&&note| note == ConversionNote::SizeLimitNotReached);
            let mut parts: Vec<_> = describe_notes(&limit_missed, strings).collect();
            parts.extend(quality_used(report.reduced_quality, strings));
            parts.push(format!("→ {}", name.to_string_lossy()));
            if item
                .info
                .as_ref()
                .is_some_and(|info| (info.width, info.height) != (report.width, report.height))
            {
                parts.push(format!("{} × {}", report.width, report.height));
            }
            parts.extend(describe_notes(&notes, strings));
            parts.join(DETAIL_SEPARATOR)
        }
        _ => {
            let mut parts = Vec::new();
            if let Some(info) = &item.info {
                parts.push(info.format.name().to_owned());
                if info.animated {
                    parts.push(strings.invoke_animated_source().into());
                }
            }
            if let Some(folder) = item.path.parent().and_then(|folder| folder.file_name()) {
                parts.push(folder.to_string_lossy().into_owned());
            }
            parts.join(DETAIL_SEPARATOR)
        }
    }
}
