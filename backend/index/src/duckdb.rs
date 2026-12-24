//! Tables as DuckDB encrypts them, which is how KopiaLens 1.x wrote its index. They leave out the identifier the format
//! asks for, so the Parquet library refuses them. Here each part is unlocked by itself (AES-GCM, so a changed or
//! damaged part is noticed), and what comes out is an ordinary table that the library reads.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use bytes::Bytes;
use parquet::file::metadata::{ParquetMetaData, ParquetMetaDataReader};

use crate::error::{Error, Result};
use crate::table::Key;

const NONCE: usize = 12;
/// The length of the table's description and the format's mark, at the very end of a file.
const END: usize = 8;

/// The first part of `sealed`, unlocked, and what comes after it. A part is its length, a nonce, and the locked text.
fn unlock<'a>(cipher: &Aes256Gcm, sealed: &'a [u8]) -> Option<(Vec<u8>, &'a [u8])> {
    let (length, rest) = sealed.split_first_chunk::<4>()?;
    let (part, after) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    let (nonce, text) = part.split_at_checked(NONCE)?;
    cipher.decrypt(Nonce::from_slice(nonce), text).ok().map(|plain| (plain, after))
}

fn cipher(key: &Key) -> Aes256Gcm {
    Aes256Gcm::new(&key.0.into())
}

fn read_at(file: &mut File, path: &Path, from: SeekFrom, length: usize) -> Result<Vec<u8>> {
    let mut out = vec![0; length];
    file.seek(from).and_then(|_| file.read_exact(&mut out)).map_err(|e| Error::file(path, e))?;
    Ok(out)
}

/// A table's description: its columns and where their blocks lie.
pub fn describe(path: &Path, key: &Key) -> Result<ParquetMetaData> {
    let damaged = || Error::table(path, "its description can't be unlocked");
    let mut file = File::open(path).map_err(|e| Error::file(path, e))?;
    let size = file.metadata().map_err(|e| Error::file(path, e))?.len();
    let end = read_at(&mut file, path, SeekFrom::End(-(END as i64)), END)?;
    let length = end.first_chunk::<4>().map_or(0, |l| u32::from_le_bytes(*l) as usize);
    if !end.ends_with(b"PARE") || (length + END) as u64 > size {
        return Err(damaged());
    }
    let last = read_at(&mut file, path, SeekFrom::End(-((length + END) as i64)), length)?;
    // A few bytes about the encryption come first. The locked part is the one whose length reaches exactly to the end.
    let reaches_end = |at: &usize| last[*at..].first_chunk::<4>().is_some_and(|l| at + 4 + u32::from_le_bytes(*l) as usize == last.len());
    let at = (0..last.len()).find(reaches_end).ok_or_else(damaged)?;
    let (plain, _) = unlock(&cipher(key), &last[at..]).ok_or_else(damaged)?;
    ParquetMetaDataReader::decode_metadata(&plain).map_err(|e| Error::table(path, e))
}

/// Some columns of one block, unlocked, and a description in which the block consists of just these bytes.
pub fn block(path: &Path, about: &ParquetMetaData, key: &Key, block: usize, wanted: &[&str]) -> Result<(ParquetMetaData, Bytes)> {
    let mut file = File::open(path).map_err(|e| Error::file(path, e))?;
    let cipher = cipher(key);
    let block = about.row_group(block);
    let mut columns = block.columns().to_vec();
    let mut plain: Vec<u8> = vec![];
    for column in &mut columns {
        if !wanted.contains(&column.column_path().string().as_str()) {
            continue;
        }
        let (from, length) = column.byte_range();
        let sealed = read_at(&mut file, path, SeekFrom::Start(from), length as usize)?;
        let has_dictionary = column.dictionary_page_offset().is_some();
        let start = plain.len();
        let mut values = start;
        let mut rest = sealed.as_slice();
        // Each page is two parts, its header and what is in it. The dictionary is the first page.
        for part in 1.. {
            if rest.is_empty() {
                break;
            }
            let (text, after) = unlock(&cipher, rest).ok_or_else(|| Error::table(path, format!("column {} can't be unlocked", column.column_path())))?;
            plain.extend_from_slice(&text);
            rest = after;
            if part == 2 && has_dictionary {
                values = plain.len();
            }
        }
        *column = column
            .clone()
            .into_builder()
            .set_dictionary_page_offset(has_dictionary.then_some(start as i64))
            .set_data_page_offset(values as i64)
            .set_total_compressed_size((plain.len() - start) as i64)
            .build()?;
    }
    let block = block.clone().into_builder().set_column_metadata(columns).build()?;
    Ok((ParquetMetaData::new(about.file_metadata().clone(), vec![block]), plain.into()))
}
