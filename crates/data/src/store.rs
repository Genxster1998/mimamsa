//! Keeps columns in files. They are Arrow files, which R and Python can open
//! as well. Large ones aren't read but mapped into memory: they open at once,
//! and only take the room that is really looked at.

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::types::Int32Type;
use arrow_array::{Array, ArrayRef, DictionaryArray, Float64Array, Int8Array, Int16Array, Int32Array, RecordBatch, StringArray};
use arrow_buffer::{BooleanBuffer, Buffer, NullBuffer, ScalarBuffer};
use arrow_ipc::convert::fb_to_schema;
use arrow_ipc::reader::{FileDecoder, read_footer_length};
use arrow_ipc::root_as_footer;
use arrow_ipc::writer::FileWriter;
use arrow_schema::{ArrowError, Field, Schema};

use crate::column::{Column, NO_WORD, Number, numbers};

/// Smaller files are simply read.
const MAPPED: u64 = 16 << 20;

/// Marks files in which the places without a value hold what [`Number::NOTHING`]
/// says. Other programs may put anything there.
const MARK: (&str, &str) = ("mimamsa", "1");

fn there(rows: usize, nothing: impl Fn(usize) -> bool) -> Option<NullBuffer> {
    let there = NullBuffer::new(BooleanBuffer::collect_bool(rows, |row| !nothing(row)));
    (there.null_count() > 0).then_some(there)
}

fn to_array(column: &Column) -> Result<ArrayRef, ArrowError> {
    let nulls = numbers!(column, values => there(values.len(), |row| values[row].is_nothing()), codes, _words => there(codes.len(), |row| codes[row] == NO_WORD));
    Ok(match column {
        Column::I8(values) => Arc::new(Int8Array::new(values.clone(), nulls)),
        Column::I16(values) => Arc::new(Int16Array::new(values.clone(), nulls)),
        Column::I32(values) => Arc::new(Int32Array::new(values.clone(), nulls)),
        Column::F64(values) => Arc::new(Float64Array::new(values.clone(), nulls)),
        Column::Text(codes, words) => Arc::new(DictionaryArray::<Int32Type>::try_new(Int32Array::new(codes.clone(), nulls), Arc::new(words.clone()))?),
    })
}

/// Writes columns to a new file, which is there completely or not at all.
pub fn save(file: &Path, names: &[&str], columns: &[Column]) -> Result<(), String> {
    let write = || -> Result<(), ArrowError> {
        let arrays = columns.iter().map(to_array).collect::<Result<Vec<_>, _>>()?;
        let fields: Vec<Field> = names.iter().zip(&arrays).map(|(name, array)| Field::new(*name, array.data_type().clone(), true)).collect();
        let schema = Schema::new_with_metadata(fields, HashMap::from([(MARK.0.to_string(), MARK.1.to_string())]));
        let batch = RecordBatch::try_new(Arc::new(schema), arrays)?;
        let new = file.with_extension("new");
        let mut writer = FileWriter::try_new_buffered(File::create(&new)?, &batch.schema())?;
        writer.write(&batch)?;
        writer.finish()?;
        writer.into_inner()?.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(&new, file)?;
        Ok(())
    };
    write().map_err(|e| format!("The data couldn't be saved in {}: {}", file.display(), plain(e)))
}

/// The columns in a file, as they were saved.
pub fn open(file: &Path) -> Result<Vec<Column>, String> {
    let read = || -> Result<Vec<Column>, ArrowError> {
        let opened = File::open(file)?;
        let bytes = if opened.metadata()?.len() < MAPPED { Buffer::from_vec(std::fs::read(file)?) } else { map(&opened)? };
        columns(&bytes)
    };
    read().map_err(|e| format!("The data in {} can't be opened: {}", file.display(), plain(e)))
}

fn plain(e: ArrowError) -> String {
    match e {
        ArrowError::IoError(_, e) => e.to_string(),
        e => e.to_string(),
    }
}

/// Lets a file's bytes be used as if they had been read.
fn map(file: &File) -> std::io::Result<Buffer> {
    // SAFETY: The bytes must not change while they are in use. These files are
    // only ever written once, under a name that is not there before, and then
    // renamed or deleted as a whole, which leaves the mapped bytes alone.
    #[allow(unsafe_code)]
    let map = unsafe { memmap2::Mmap::map(file)? };
    Ok(Buffer::from(bytes::Bytes::from_owner(map)))
}

fn columns(bytes: &Buffer) -> Result<Vec<Column>, ArrowError> {
    let broken = || ArrowError::IpcError("it is damaged or isn't one of Mimamsa's files.".into());
    let end = bytes.len().checked_sub(10).ok_or_else(broken)?;
    let length = read_footer_length(bytes[end..].try_into().map_err(|_| broken())?).map_err(|_| broken())?;
    let footer = root_as_footer(&bytes[end.checked_sub(length).ok_or_else(broken)?..end]).map_err(|_| broken())?;
    let schema = fb_to_schema(footer.schema().ok_or_else(broken)?);
    let ours = schema.metadata().get(MARK.0).is_some_and(|v| v == MARK.1);
    let mut decoder = FileDecoder::new(Arc::new(schema), footer.version());
    let part = |block: &arrow_ipc::Block| {
        let (from, length) = (usize::try_from(block.offset()).ok(), usize::try_from(block.bodyLength() + i64::from(block.metaDataLength())).ok());
        from.zip(length).filter(|(from, length)| from.checked_add(*length).is_some_and(|to| to <= bytes.len())).map(|(from, length)| bytes.slice_with_length(from, length)).ok_or_else(broken)
    };
    for block in footer.dictionaries().iter().flatten() {
        decoder.read_dictionary(block, &part(block)?)?;
    }
    let batches = footer.recordBatches().ok_or_else(broken)?;
    if !ours || batches.len() != 1 {
        return Err(broken());
    }
    let batch = decoder.read_record_batch(batches.get(0), &part(batches.get(0))?)?.ok_or_else(broken)?;
    batch.columns().iter().map(|array| from_array(array).ok_or_else(broken)).collect()
}

fn from_array(array: &ArrayRef) -> Option<Column> {
    let any = array.as_any();
    if let Some(a) = any.downcast_ref::<Int8Array>() {
        Some(Column::I8(a.values().clone()))
    } else if let Some(a) = any.downcast_ref::<Int16Array>() {
        Some(Column::I16(a.values().clone()))
    } else if let Some(a) = any.downcast_ref::<Int32Array>() {
        Some(Column::I32(a.values().clone()))
    } else if let Some(a) = any.downcast_ref::<Float64Array>() {
        Some(Column::F64(a.values().clone()))
    } else if let Some(a) = any.downcast_ref::<DictionaryArray<Int32Type>>() {
        let codes: ScalarBuffer<i32> = a.keys().values().clone();
        Some(Column::Text(codes, a.values().as_any().downcast_ref::<StringArray>()?.clone()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mimamsa-store-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn columns_come_back_as_they_were() {
        let dir = folder("back");
        const NO: f64 = f64::NAN;
        // Large enough to be mapped, and small.
        for rows in [3_000_000, 5] {
            let numbers = |f: fn(usize) -> f64| Column::from_numbers(&(0..rows).map(f).collect::<Vec<_>>());
            let saved = [
                numbers(|r| if r % 7 == 3 { NO } else { (r % 5) as f64 }),
                numbers(|r| (r % 5) as f64 * 100.0),
                numbers(|r| if r == 0 { NO } else { r as f64 * 700.0 }),
                numbers(|r| if r % 2 == 1 { NO } else { r as f64 / 3.0 }),
                Column::from_texts((0..rows).map(|r| [Some("north"), None, Some("Süd"), Some("")][r % 4])).unwrap(),
            ];
            let file = dir.join("1.arrow");
            save(&file, &["a", "b", "c", "d", "e"], &saved).unwrap();
            let opened = open(&file).unwrap();
            assert_eq!(opened.len(), 5);
            for (a, b) in saved.iter().zip(&opened) {
                assert_eq!((std::mem::discriminant(a), a.len(), a.nothing()), (std::mem::discriminant(b), b.len(), b.nothing()));
                assert!((0..rows).all(|r| a.number(r).to_bits() == b.number(r).to_bits() && a.text(r) == b.text(r)));
            }
            // What is open stays readable when the file goes.
            std::fs::remove_file(&file).unwrap();
            assert_eq!(opened[0].number(1), 1.0);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_broken_file_does_no_harm() {
        let dir = folder("broken");
        let file = dir.join("1.arrow");
        save(&file, &["a"], &[Column::from_numbers(&[1.0, 2.0])]).unwrap();
        let good = std::fs::read(&file).unwrap();
        for bad in [Vec::new(), b"ARROW1".to_vec(), vec![0; 500], good[..good.len() - 20].to_vec(), [&good[..40], &good[good.len() - 200..]].concat()] {
            std::fs::write(&file, bad).unwrap();
            let problem = open(&file).unwrap_err();
            assert!(problem.contains("can't be opened"), "{problem}");
        }
        assert!(open(&dir.join("none.arrow")).unwrap_err().contains("none.arrow"));
        assert!(save(&dir.join("no/folder.arrow"), &["a"], &[Column::from_numbers(&[1.0])]).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
