//! Tables on disk: ordinary Parquet files, encrypted the standard way when a key is given.

use std::fs::File;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::types::{ArrowPrimitiveType, Int64Type};
use arrow_array::{Array, ArrayRef, FixedSizeBinaryArray, Int64Array, PrimitiveArray, RecordBatch, StringArray, UInt8Array, UInt16Array, UInt32Array, UInt64Array};
use arrow_schema::DataType;
use bytes::Bytes;
use parquet::arrow::arrow_reader::{ArrowReaderMetadata, ArrowReaderOptions, ParquetRecordBatchReader, ParquetRecordBatchReaderBuilder};
use parquet::arrow::arrow_writer::{ArrowColumnChunk, compute_leaves};
use parquet::arrow::{ArrowWriter, ProjectionMask};
use parquet::basic::{Compression, Encoding, ZstdLevel};
use parquet::encryption::decrypt::FileDecryptionProperties;
use parquet::encryption::encrypt::FileEncryptionProperties;
use parquet::file::properties::{WriterProperties, WriterPropertiesBuilder};
use parquet::file::reader::ChunkReader;
use parquet::schema::types::ColumnPath;
use rayon::prelude::*;

use crate::duckdb;
use crate::error::{Error, Result};
use crate::text::Names;

/// The key of an encrypted index.
#[derive(Clone)]
pub struct Key(pub [u8; 32]);

/// Rows that are packed, and later unpacked, together. Small enough that reading one folder is quick.
const GROUP: usize = 122_880;
const READ_BATCH: usize = 16_384;

/// One table, opened: its description is read, its rows aren't yet.
pub struct Table {
    path: std::path::PathBuf,
    about: ArrowReaderMetadata,
    /// Of a table that DuckDB encrypted: its blocks are unlocked before the library sees them.
    duckdb: Option<Key>,
    /// Of a table that isn't on disk: all of it.
    content: Option<Bytes>,
}

impl Table {
    pub fn open(path: &Path, key: Option<&Key>) -> Result<Table> {
        let file = File::open(path).map_err(|e| Error::file(path, e))?;
        let mut options = ArrowReaderOptions::new();
        if is_encrypted(path)? {
            let key = key.ok_or(Error::Locked)?;
            options = options.with_file_decryption_properties(FileDecryptionProperties::builder(key.0.to_vec()).build()?);
        }
        let about = ArrowReaderMetadata::load(&file, options).map_err(|e| Error::table(path, e))?;
        Ok(Table { path: path.to_path_buf(), about, duckdb: None, content: None })
    }

    /// A table that is only in memory. `name`: what it is called when something is wrong with it.
    pub fn of_bytes(content: Vec<u8>, name: &Path, key: Option<&Key>) -> Result<Table> {
        let content = Bytes::from(content);
        let mut options = ArrowReaderOptions::new();
        if content.starts_with(b"PARE") {
            options = options.with_file_decryption_properties(FileDecryptionProperties::builder(key.ok_or(Error::Locked)?.0.to_vec()).build()?);
        }
        let about = ArrowReaderMetadata::load(&content, options).map_err(|e| Error::table(name, e))?;
        Ok(Table { path: name.to_path_buf(), about, duckdb: None, content: Some(content) })
    }

    /// A table written by DuckDB, encrypted or not.
    pub fn open_duckdb(path: &Path, key: Option<&Key>) -> Result<Table> {
        if !is_encrypted(path)? {
            return Self::open(path, None);
        }
        let key = key.ok_or(Error::Locked)?;
        let about = ArrowReaderMetadata::try_new(Arc::new(duckdb::describe(path, key)?), ArrowReaderOptions::new()).map_err(|e| Error::table(path, e))?;
        Ok(Table { path: path.to_path_buf(), about, duckdb: Some(key.clone()), content: None })
    }

    pub fn rows(&self) -> usize {
        self.about.metadata().file_metadata().num_rows() as usize
    }

    pub fn has(&self, column: &str) -> bool {
        self.about.schema().index_of(column).is_ok()
    }

    fn groups(&self) -> Vec<usize> {
        self.about.metadata().row_groups().iter().map(|g| g.num_rows() as usize).collect()
    }

    fn group(&self, group: usize, columns: &[&str], batch: usize) -> Result<impl Iterator<Item = Result<RecordBatch>> + '_> {
        for c in columns {
            if !self.has(c) {
                return Err(Error::Damaged(format!("{} has no column {c}", self.path.display())));
            }
        }
        let reader = if let Some(key) = &self.duckdb {
            let (about, bytes) = duckdb::block(&self.path, self.about.metadata(), key, group, columns)?;
            let about = ArrowReaderMetadata::try_new(Arc::new(about), ArrowReaderOptions::new()).map_err(|e| Error::table(&self.path, e))?;
            batches(bytes, about, 0, columns, batch)?
        } else if let Some(content) = &self.content {
            batches(content.clone(), self.about.clone(), group, columns, batch)?
        } else {
            let file = File::open(&self.path).map_err(|e| Error::file(&self.path, e))?;
            batches(file, self.about.clone(), group, columns, batch)?
        };
        Ok(reader.map(|b| b.map_err(|e| Error::table(&self.path, e))))
    }

    /// Runs `f` over the whole table in blocks, on all threads, and returns the results in the table's order.
    pub fn scan<T: Send>(&self, columns: &[&str], f: impl Fn(&RecordBatch) -> Result<T> + Sync) -> Result<Vec<T>> {
        let parts: Vec<Result<Vec<T>>> = (0..self.groups().len()).into_par_iter().map(|g| self.group(g, columns, GROUP)?.map(|b| f(&b?)).collect()).collect();
        let mut out = Vec::with_capacity(parts.len());
        for p in parts {
            out.extend(p?);
        }
        Ok(out)
    }

    /// Hands some columns over block by block, in order, with the number of each block's first row. As many blocks as
    /// there are threads are unpacked ahead.
    pub fn each_block(&self, columns: &[&str], mut each: impl FnMut(usize, &RecordBatch) -> Result<()>) -> Result<()> {
        let starts = self.block_starts();
        let blocks: Vec<usize> = (0..starts.len() - 1).collect();
        for some in blocks.chunks(rayon::current_num_threads()) {
            let read = some.par_iter().map(|b| self.block(*b, columns)).collect::<Result<Vec<_>>>()?;
            some.iter().zip(&read).try_for_each(|(b, block)| each(starts[*b], block))?;
        }
        Ok(())
    }

    /// One whole column, each block unpacked straight into its place.
    pub fn numbers<T: ArrowPrimitiveType>(&self, column: &str, missing: T::Native) -> Result<Vec<T::Native>>
    where
        T::Native: Send + Sync,
    {
        let groups = self.groups();
        let mut out = vec![missing; groups.iter().sum()];
        let mut parts = Vec::with_capacity(groups.len());
        let mut rest = out.as_mut_slice();
        for (g, n) in groups.iter().enumerate() {
            let (mine, after) = rest.split_at_mut(*n);
            parts.push((g, mine));
            rest = after;
        }
        parts.into_par_iter().try_for_each(|(g, place)| -> Result<()> {
            let mut at = 0;
            for batch in self.group(g, &[column], READ_BATCH)? {
                let values = numbers::<T>(&batch?, column)?;
                let here = place.get_mut(at..at + values.len()).ok_or_else(|| Error::Damaged(format!("{} is longer than it says", self.path.display())))?;
                if values.null_count() == 0 {
                    here.copy_from_slice(values.values());
                } else {
                    for (h, v) in here.iter_mut().zip(values.iter()) {
                        *h = v.unwrap_or(missing);
                    }
                }
                at += values.len();
            }
            Ok(())
        })?;
        Ok(out)
    }

    pub fn texts(&self, column: &str) -> Result<Vec<String>> {
        Ok(self.scan(&[column], |b| texts(b, column).map(|t| (0..t.len()).map(|i| if t.is_null(i) { String::new() } else { t.value(i).to_owned() }).collect::<Vec<_>>()))?.concat())
    }

    pub fn names(&self, column: &str) -> Result<Names> {
        let parts = self.scan(&[column], |b| {
            let t = texts(b, column)?;
            let mut names = Names::default();
            (0..t.len()).for_each(|i| names.push(t.value(i)));
            Ok(names)
        })?;
        // Each part goes as soon as it was taken over, so that the names are never held twice
        let mut all = Names::with_room_for(&parts);
        parts.into_iter().for_each(|p| all.append(&p));
        Ok(all)
    }

    /// The number of each block's first row, and after them the number of rows.
    pub fn block_starts(&self) -> Vec<usize> {
        let mut at = 0;
        std::iter::once(0)
            .chain(self.groups().into_iter().map(|n| {
                at += n;
                at
            }))
            .collect()
    }

    /// Unpacks everything once, which finds any damage.
    pub fn read_through(&self) -> Result<()> {
        let columns: Vec<&str> = self.about.schema().fields().iter().map(|f| f.name().as_str()).collect();
        (0..self.groups().len()).into_par_iter().try_for_each(|block| self.group(block, &columns, GROUP)?.try_for_each(|b| b.map(drop)))
    }

    /// Some columns of one block, unpacked.
    pub fn block(&self, block: usize, columns: &[&str]) -> Result<RecordBatch> {
        let parts = self.group(block, columns, GROUP)?.collect::<Result<Vec<_>>>()?;
        match parts.as_slice() {
            [one] => Ok(one.clone()),
            [] => Err(Error::Damaged(format!("{} has an empty block", self.path.display()))),
            [first, ..] => Ok(arrow_select::concat::concat_batches(&first.schema(), &parts)?),
        }
    }
}

fn batches(from: impl ChunkReader + 'static, about: ArrowReaderMetadata, group: usize, columns: &[&str], batch: usize) -> Result<ParquetRecordBatchReader> {
    let builder = ParquetRecordBatchReaderBuilder::new_with_metadata(from, about);
    let mask = ProjectionMask::columns(builder.parquet_schema(), columns.iter().copied());
    Ok(builder.with_projection(mask).with_row_groups(vec![group]).with_batch_size(batch).build()?)
}

pub fn is_encrypted(path: &Path) -> Result<bool> {
    use std::io::Read;
    let mut first = [0u8; 4];
    File::open(path).and_then(|mut f| f.read_exact(&mut first)).map_err(|e| Error::file(path, e))?;
    match &first {
        b"PARE" => Ok(true),
        b"PAR1" => Ok(false),
        _ => Err(Error::Damaged(format!("{} isn't a table", path.display()))),
    }
}

pub fn numbers<T: ArrowPrimitiveType>(batch: &RecordBatch, column: &str) -> Result<PrimitiveArray<T>> {
    let values = batch.column_by_name(column).ok_or_else(|| Error::Damaged(format!("no column {column}")))?;
    if let Some(v) = values.as_primitive_opt::<T>() {
        return Ok(v.clone());
    }
    let cast = arrow_cast::cast(values, &T::DATA_TYPE)?;
    cast.as_primitive_opt::<T>().cloned().ok_or_else(|| Error::Damaged(format!("column {column} holds no numbers")))
}

pub fn texts(batch: &RecordBatch, column: &str) -> Result<StringArray> {
    let values = batch.column_by_name(column).ok_or_else(|| Error::Damaged(format!("no column {column}")))?;
    values.as_string_opt::<i32>().cloned().ok_or_else(|| Error::Damaged(format!("column {column} holds no text")))
}

pub fn yes_no(batch: &RecordBatch, column: &str) -> Result<arrow_array::BooleanArray> {
    let values = batch.column_by_name(column).ok_or_else(|| Error::Damaged(format!("no column {column}")))?;
    values.as_boolean_opt().cloned().ok_or_else(|| Error::Damaged(format!("column {column} holds no yes or no")))
}

pub fn fixed(batch: &RecordBatch, column: &str) -> Result<FixedSizeBinaryArray> {
    let values = batch.column_by_name(column).ok_or_else(|| Error::Damaged(format!("no column {column}")))?;
    values.as_fixed_size_binary_opt().cloned().ok_or_else(|| Error::Damaged(format!("column {column} holds no ids")))
}

/// A column to be written, made a block at a time, so that a large table is never held twice.
pub struct Written<'a> {
    name: &'static str,
    of: Box<dyn Fn(Range<usize>) -> Result<ArrayRef> + Sync + Send + 'a>,
}

impl<'a> Written<'a> {
    fn new(name: &'static str, of: impl Fn(Range<usize>) -> ArrayRef + Sync + Send + 'a) -> Self {
        Written { name, of: Box::new(move |rows| Ok(of(rows))) }
    }

    pub fn u8s(name: &'static str, get: impl Fn(usize) -> u8 + Sync + Send + 'a) -> Self {
        Self::new(name, move |rows| Arc::new(UInt8Array::from_iter_values(rows.map(&get))))
    }

    pub fn u16s(name: &'static str, get: impl Fn(usize) -> u16 + Sync + Send + 'a) -> Self {
        Self::new(name, move |rows| Arc::new(UInt16Array::from_iter_values(rows.map(&get))))
    }

    pub fn u32s(name: &'static str, get: impl Fn(usize) -> u32 + Sync + Send + 'a) -> Self {
        Self::new(name, move |rows| Arc::new(UInt32Array::from_iter_values(rows.map(&get))))
    }

    pub fn u64s(name: &'static str, get: impl Fn(usize) -> u64 + Sync + Send + 'a) -> Self {
        Self::new(name, move |rows| Arc::new(UInt64Array::from_iter_values(rows.map(&get))))
    }

    pub fn i64s(name: &'static str, get: impl Fn(usize) -> i64 + Sync + Send + 'a) -> Self {
        Self::new(name, move |rows| Arc::new(Int64Array::from_iter_values(rows.map(&get))))
    }

    pub fn texts(name: &'static str, get: impl Fn(usize) -> &'a str + Sync + Send + 'a) -> Self {
        Self::new(name, move |rows| Arc::new(StringArray::from_iter_values(rows.map(&get))))
    }

    pub fn ids(name: &'static str, ids: &'a [u8], width: usize) -> Self {
        let of = move |rows: Range<usize>| -> Result<ArrayRef> {
            Ok(Arc::new(FixedSizeBinaryArray::try_new(width as i32, ids[rows.start * width..rows.end * width].to_vec().into(), None)?))
        };
        Written { name, of: Box::new(of) }
    }
}

/// Writes one table, packing each column in the way that comes out smallest on a sample of it.
pub fn write(path: &Path, rows: usize, columns: &[Written], key: Option<&Key>) -> Result<u64> {
    let block = |g: usize| {
        let from = (g * GROUP).min(rows);
        let made: Vec<(&str, ArrayRef)> = columns.iter().map(|c| Ok((c.name, (c.of)(from..rows.min(from + GROUP))?))).collect::<Result<_>>()?;
        Ok(RecordBatch::try_from_iter(made)?)
    };
    write_blocks(path, rows.div_ceil(GROUP).max(1), block, key)
}

/// Writes a table once more, encrypted or not, and makes sure that the copy holds the same.
pub fn copy(from: &Table, path: &Path, key: Option<&Key>) -> Result<u64> {
    let columns: Vec<String> = from.about.schema().fields().iter().map(|f| f.name().clone()).collect();
    let columns: Vec<&str> = columns.iter().map(String::as_str).collect();
    let empty = RecordBatch::new_empty(Arc::new(from.about.schema().as_ref().clone()));
    let block = |g: usize| if from.groups().is_empty() { Ok(empty.clone()) } else { from.block(g, &columns) };
    let size = write_blocks(path, from.groups().len().max(1), block, key)?;
    let copy = Table::open(path, key)?;
    let is_same = |g: usize| Ok::<_, Error>(from.block(g, &columns)?.columns() == copy.block(g, &columns)?.columns());
    if is_encrypted(path)? != key.is_some()
        || from.groups() != copy.groups()
        || !(0..from.groups().len()).into_par_iter().map(is_same).collect::<Result<Vec<_>>>()?.into_iter().all(|s| s)
    {
        return Err(Error::Damaged(format!("{} came out different from what it was copied from", path.display())));
    }
    Ok(size)
}

/// Writes a table once more with a number added to some of its columns. The value `none` stays what it is.
pub fn copy_moved(from: &Table, path: &Path, key: Option<&Key>, moved: &[(&str, i64)], none: i64) -> Result<u64> {
    let schema = Arc::new(from.about.schema().as_ref().clone());
    let columns: Vec<&str> = schema.fields().iter().map(|f| f.name().as_str()).collect();
    let block = |g: usize| {
        let batch = if from.groups().is_empty() { RecordBatch::new_empty(schema.clone()) } else { from.block(g, &columns)? };
        let change = |(name, array): (&&str, &ArrayRef)| -> Result<ArrayRef> {
            let Some((_, by)) = moved.iter().find(|(n, _)| n == name) else { return Ok(array.clone()) };
            let times = array.as_primitive_opt::<Int64Type>().ok_or_else(|| Error::Damaged(format!("{name} holds no times")))?;
            Ok(Arc::new(times.unary::<_, Int64Type>(|t| if t == none { t } else { t.saturating_add(*by) })))
        };
        let arrays = columns.iter().zip(batch.columns()).map(change).collect::<Result<Vec<_>>>()?;
        RecordBatch::try_new(batch.schema(), arrays).map_err(|e| Error::Damaged(e.to_string()))
    };
    write_blocks(path, from.groups().len().max(1), block, key)
}

/// How many blocks of a table are made and packed side by side.
const AT_ONCE: usize = 4;

fn write_blocks(path: &Path, groups: usize, block: impl Fn(usize) -> Result<RecordBatch> + Sync, key: Option<&Key>) -> Result<u64> {
    let sample = if groups < 2 { vec![block(0)?] } else { vec![block(groups / 3)?, block(2 * groups / 3)?] };
    let schema = sample[0].schema();
    let picked: Vec<Result<(ColumnPath, Option<Encoding>)>> =
        (0..schema.fields().len()).into_par_iter().map(|c| Ok((ColumnPath::from(schema.field(c).name().as_str()), smallest(&sample, c)?))).collect();
    let mut plan = base();
    for p in picked {
        let (column, encoding) = p?;
        plan = packed(plan, column, encoding);
    }
    if let Some(key) = key {
        plan = plan.with_file_encryption_properties(FileEncryptionProperties::builder(key.0.to_vec()).build()?);
    }
    let file = File::create(path).map_err(|e| Error::file(path, e))?;
    let (mut writer, packing) = ArrowWriter::try_new(&file, schema.clone(), Some(plan.build()))?.into_serialized_writer()?;
    let pack = |g: usize| -> Result<Vec<ArrowColumnChunk>> {
        let made = if groups < 2 { sample[0].clone() } else { block(g)? };
        if made.num_rows() == 0 {
            return Ok(vec![]);
        }
        let columns = packing.create_column_writers(g)?.into_par_iter().zip(made.columns()).zip(&schema.fields()[..]);
        columns
            .map(|((mut column, values), field)| {
                compute_leaves(field, values)?.iter().try_for_each(|leaf| column.write(leaf))?;
                Ok(column.close()?)
            })
            .collect()
    };
    for some in (0..groups).collect::<Vec<_>>().chunks(AT_ONCE) {
        for columns in some.par_iter().map(|g| pack(*g)).collect::<Result<Vec<_>>>()?.into_iter().filter(|c| !c.is_empty()) {
            let mut group = writer.next_row_group()?;
            columns.into_iter().try_for_each(|c| c.append_to_row_group(&mut group))?;
            group.close()?;
        }
    }
    writer.close()?;
    file.sync_all().map_err(|e| Error::file(path, e))?;
    Ok(file.metadata().map_err(|e| Error::file(path, e))?.len())
}

fn base() -> WriterPropertiesBuilder {
    // One page per column block: reading always takes whole blocks
    WriterProperties::builder()
        .set_compression(Compression::ZSTD(ZstdLevel::default()))
        .set_max_row_group_row_count(Some(GROUP))
        .set_data_page_row_count_limit(usize::MAX)
        .set_data_page_size_limit(1 << 30)
        .set_dictionary_page_size_limit(1 << 30)
}

fn packed(plan: WriterPropertiesBuilder, column: ColumnPath, encoding: Option<Encoding>) -> WriterPropertiesBuilder {
    let plan = plan.set_column_dictionary_enabled(column.clone(), encoding.is_none());
    match encoding {
        Some(e) => plan.set_column_encoding(column, e),
        None => plan,
    }
}

/// From this many bytes on, the ways to pack a sample are tried one after another.
const LARGE_SAMPLE: usize = 8 << 20;

/// `None` stands for a dictionary of the values.
fn smallest(sample: &[RecordBatch], column: usize) -> Result<Option<Encoding>> {
    let field = sample[0].schema_ref().field(column).clone();
    let choices: &[Option<Encoding>] = match field.data_type() {
        DataType::Utf8 => &[None, Some(Encoding::PLAIN), Some(Encoding::DELTA_BYTE_ARRAY), Some(Encoding::DELTA_LENGTH_BYTE_ARRAY)],
        DataType::FixedSizeBinary(_) => &[Some(Encoding::PLAIN)],
        DataType::UInt32 | DataType::UInt64 | DataType::Int64 => &[None, Some(Encoding::PLAIN), Some(Encoding::DELTA_BINARY_PACKED), Some(Encoding::BYTE_STREAM_SPLIT)],
        _ => &[None, Some(Encoding::PLAIN), Some(Encoding::DELTA_BINARY_PACKED)],
    };
    if choices.len() == 1 {
        return Ok(choices[0]);
    }
    // Long texts are held several times over while they are packed
    let is_large = sample.iter().map(|s| s.column(column).get_array_memory_size()).sum::<usize>() > LARGE_SAMPLE;
    let sizes: Vec<Result<usize>> = choices
        .par_iter()
        .with_min_len(if is_large { choices.len() } else { 1 })
        .map(|choice| {
            let plan = packed(base(), ColumnPath::from(field.name().as_str()), *choice).build();
            let mut writer = ArrowWriter::try_new(Vec::new(), Arc::new(arrow_schema::Schema::new(vec![field.clone()])), Some(plan))?;
            for s in sample {
                writer.write(&s.project(&[column])?)?;
                writer.flush()?;
            }
            Ok(writer.into_inner()?.len())
        })
        .collect();
    let mut best = (usize::MAX, None);
    for (size, choice) in sizes.into_iter().zip(choices) {
        let size = size?;
        if size < best.0 {
            best = (size, *choice);
        }
    }
    Ok(best.1)
}
