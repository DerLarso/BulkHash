use chrono::{DateTime, Utc};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, MapAccess, Visitor},
    ser::SerializeStruct,
};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::io::Write;
use std::path::{Component, Path};

use crate::core::structs::file_info::FileInfo;
pub use crate::core::structs::file_metadata::FileMetadata;

/// Maximum supported directory nesting depth when deserializing `DirectoryNode` JSON payloads.
pub const MAX_DIRECTORY_TREE_DEPTH: usize = 4_096;

/// Single-pass structural and byte-size summary counts for a [`DirectoryNode`] subtree.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DirectoryTreeCounts {
    pub file_count: usize,
    pub hashed_file_count: usize,
    pub error_count: usize,
    pub total_size: u64,
    pub hashed_size: u64,
}

/// Per-file entry stored inside a [`DirectoryNode`], combining the hash result
/// (or error message) with extended file metadata such as size and last
/// modification timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub result: Result<String, String>,
    pub size: Option<u64>,
    pub modified_utc: Option<DateTime<Utc>>,
}

impl FileEntry {
    #[must_use]
    pub const fn new(
        result: Result<String, String>,
        size: Option<u64>,
        modified_utc: Option<DateTime<Utc>>,
    ) -> Self {
        Self {
            result,
            size,
            modified_utc,
        }
    }

    #[must_use]
    pub const fn from_result(result: Result<String, String>) -> Self {
        Self {
            result,
            size: None,
            modified_utc: None,
        }
    }

    #[must_use]
    pub const fn from_hash(
        hash: String,
        size: Option<u64>,
        modified_utc: Option<DateTime<Utc>>,
    ) -> Self {
        Self {
            result: Ok(hash),
            size,
            modified_utc,
        }
    }

    #[must_use]
    pub const fn from_error(
        error: String,
        size: Option<u64>,
        modified_utc: Option<DateTime<Utc>>,
    ) -> Self {
        Self {
            result: Err(error),
            size,
            modified_utc,
        }
    }

    #[must_use]
    pub const fn with_metadata(result: Result<String, String>, metadata: FileMetadata) -> Self {
        Self {
            result,
            size: metadata.size(),
            modified_utc: metadata.modified_utc(),
        }
    }

    #[must_use]
    pub fn from_file_info(file: &FileInfo) -> Self {
        let result = match file.get_result() {
            Ok(hash) => Ok(hash.clone()),
            Err(err) => Err(err.to_string()),
        };
        Self::with_metadata(result, file.get_metadata())
    }

    #[must_use]
    pub fn hash(&self) -> Option<&str> {
        self.result.as_deref().ok()
    }

    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.result.as_ref().err().map(String::as_str)
    }

    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.result.is_ok()
    }

    #[must_use]
    pub const fn is_err(&self) -> bool {
        self.result.is_err()
    }

    #[must_use]
    pub const fn size(&self) -> Option<u64> {
        self.size
    }

    #[must_use]
    pub const fn modified_utc(&self) -> Option<DateTime<Utc>> {
        self.modified_utc
    }

    #[must_use]
    pub const fn metadata(&self) -> FileMetadata {
        FileMetadata::new(self.size, self.modified_utc)
    }
}

impl From<Result<String, String>> for FileEntry {
    fn from(result: Result<String, String>) -> Self {
        Self::from_result(result)
    }
}

impl From<&FileInfo> for FileEntry {
    fn from(file: &FileInfo) -> Self {
        Self::from_file_info(file)
    }
}

impl Serialize for FileEntry {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let field_count =
            1 + usize::from(self.size.is_some()) + usize::from(self.modified_utc.is_some());
        let mut state = serializer.serialize_struct("FileEntry", field_count)?;
        match &self.result {
            Ok(hash) => state.serialize_field("hash", hash)?,
            Err(error) => state.serialize_field("error", error)?,
        }
        if let Some(size) = self.size {
            state.serialize_field("size", &size)?;
        }
        if let Some(modified_utc) = self.modified_utc {
            state.serialize_field("modified_utc", &modified_utc)?;
        }
        state.end()
    }
}

#[derive(Deserialize)]
enum FileEntryField {
    #[serde(rename = "hash")]
    Hash,
    #[serde(rename = "error")]
    Error,
    #[serde(rename = "Ok")]
    LegacyOk,
    #[serde(rename = "Err")]
    LegacyErr,
    #[serde(rename = "size")]
    Size,
    #[serde(rename = "modified_utc")]
    ModifiedUtc,
    #[serde(other)]
    Ignore,
}

struct FileEntryVisitor;

impl<'de> Visitor<'de> for FileEntryVisitor {
    type Value = FileEntry;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a file entry object with 'hash'/'error' (or legacy 'Ok'/'Err')")
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut hash: Option<String> = None;
        let mut error: Option<String> = None;
        let mut size: Option<Option<u64>> = None;
        let mut modified_utc: Option<Option<DateTime<Utc>>> = None;

        while let Some(field) = map.next_key::<FileEntryField>()? {
            match field {
                FileEntryField::Hash | FileEntryField::LegacyOk => {
                    if hash.is_some() {
                        return Err(de::Error::duplicate_field("hash"));
                    }
                    hash = Some(map.next_value()?);
                }
                FileEntryField::Error | FileEntryField::LegacyErr => {
                    if error.is_some() {
                        return Err(de::Error::duplicate_field("error"));
                    }
                    error = Some(map.next_value()?);
                }
                FileEntryField::Size => {
                    if size.is_some() {
                        return Err(de::Error::duplicate_field("size"));
                    }
                    size = Some(map.next_value()?);
                }
                FileEntryField::ModifiedUtc => {
                    if modified_utc.is_some() {
                        return Err(de::Error::duplicate_field("modified_utc"));
                    }
                    modified_utc = Some(map.next_value()?);
                }
                FileEntryField::Ignore => {
                    let _ = map.next_value::<de::IgnoredAny>()?;
                }
            }
        }

        let result = match (hash, error) {
            (Some(h), None) => Ok(h),
            (None, Some(e)) => Err(e),
            (Some(_), Some(_)) => {
                return Err(de::Error::custom(
                    "file entry cannot specify both 'hash' and 'error'",
                ));
            }
            (None, None) => {
                return Err(de::Error::custom(
                    "file entry must specify either 'hash' or 'error'",
                ));
            }
        };

        Ok(FileEntry {
            result,
            size: size.flatten(),
            modified_utc: modified_utc.flatten(),
        })
    }
}

impl<'de> Deserialize<'de> for FileEntry {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_map(FileEntryVisitor)
    }
}

#[derive(Debug, Eq)]
pub struct DirectoryNode {
    pub name: String,
    pub files: BTreeMap<String, FileEntry>,
    pub sub_directories: BTreeMap<String, Self>,
}

impl Clone for DirectoryNode {
    fn clone(&self) -> Self {
        struct CloneFrame<'a> {
            key_in_parent: Option<String>,
            name: String,
            files: BTreeMap<String, FileEntry>,
            built_subdirs: BTreeMap<String, DirectoryNode>,
            pending: std::collections::btree_map::Iter<'a, String, DirectoryNode>,
        }

        if self.sub_directories.is_empty() {
            return Self {
                name: self.name.clone(),
                files: self.files.clone(),
                sub_directories: BTreeMap::new(),
            };
        }

        let mut stack = vec![CloneFrame {
            key_in_parent: None,
            name: self.name.clone(),
            files: self.files.clone(),
            built_subdirs: BTreeMap::new(),
            pending: self.sub_directories.iter(),
        }];

        loop {
            let next_child = stack
                .last_mut()
                .and_then(|top| top.pending.next().map(|(k, v)| (k.clone(), v)));

            if let Some((child_key, child_node)) = next_child {
                if child_node.sub_directories.is_empty() {
                    let leaf = Self {
                        name: child_node.name.clone(),
                        files: child_node.files.clone(),
                        sub_directories: BTreeMap::new(),
                    };
                    if let Some(parent) = stack.last_mut() {
                        parent.built_subdirs.insert(child_key, leaf);
                    }
                } else {
                    stack.push(CloneFrame {
                        key_in_parent: Some(child_key),
                        name: child_node.name.clone(),
                        files: child_node.files.clone(),
                        built_subdirs: BTreeMap::new(),
                        pending: child_node.sub_directories.iter(),
                    });
                }
                continue;
            }

            let Some(finished) = stack.pop() else {
                unreachable!("clone stack always contains at least root frame");
            };
            let node = Self {
                name: finished.name,
                files: finished.files,
                sub_directories: finished.built_subdirs,
            };

            if let Some(parent) = stack.last_mut() {
                if let Some(key) = finished.key_in_parent {
                    parent.built_subdirs.insert(key, node);
                }
            } else {
                return node;
            }
        }
    }
}

impl PartialEq for DirectoryNode {
    fn eq(&self, other: &Self) -> bool {
        let mut stack = vec![(self, other)];
        while let Some((a, b)) = stack.pop() {
            if a.name != b.name
                || a.files.len() != b.files.len()
                || a.sub_directories.len() != b.sub_directories.len()
                || a.files != b.files
            {
                return false;
            }
            for ((ka, va), (kb, vb)) in a.sub_directories.iter().zip(b.sub_directories.iter()) {
                if ka != kb {
                    return false;
                }
                stack.push((va, vb));
            }
        }
        true
    }
}

const MAX_SERDE_RECURSION_DEPTH: usize = 128;

thread_local! {
    static SERDE_SER_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SERDE_DE_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct SerdeDepthGuard {
    key: &'static std::thread::LocalKey<std::cell::Cell<usize>>,
}

impl SerdeDepthGuard {
    fn enter(key: &'static std::thread::LocalKey<std::cell::Cell<usize>>) -> Result<Self, usize> {
        let next = key.with(|cell| {
            let current = cell.get();
            if current >= MAX_SERDE_RECURSION_DEPTH {
                return Err(current);
            }
            cell.set(current + 1);
            Ok(current + 1)
        })?;
        let _ = next;
        Ok(Self { key })
    }
}

impl Drop for SerdeDepthGuard {
    fn drop(&mut self) {
        self.key.with(|cell| {
            cell.set(cell.get().saturating_sub(1));
        });
    }
}

impl Serialize for DirectoryNode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        // Guard against stack overflow on arbitrarily deep trees (up to `MAX_DIRECTORY_TREE_DEPTH`);
        // callers with deep trees should use iterative `DirectoryNode::write_json_to`.
        let _guard = SerdeDepthGuard::enter(&SERDE_SER_DEPTH).map_err(|_| {
            serde::ser::Error::custom(format!(
                "DirectoryNode serde serialization exceeded recursion limit ({MAX_SERDE_RECURSION_DEPTH}); use DirectoryNode::write_json_to for deep trees"
            ))
        })?;
        let mut state = serializer.serialize_struct("DirectoryNode", 3)?;
        state.serialize_field("name", &self.name)?;
        state.serialize_field("files", &self.files)?;
        state.serialize_field("sub_directories", &self.sub_directories)?;
        state.end()
    }
}

impl<'de> Deserialize<'de> for DirectoryNode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        enum DirField {
            #[serde(rename = "name")]
            Name,
            #[serde(rename = "files")]
            Files,
            #[serde(rename = "sub_directories")]
            SubDirectories,
            #[serde(other)]
            Ignore,
        }

        struct DirNodeVisitor;

        impl<'de> Visitor<'de> for DirNodeVisitor {
            type Value = DirectoryNode;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a DirectoryNode object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut name: Option<String> = None;
                let mut files: Option<BTreeMap<String, FileEntry>> = None;
                let mut sub_directories: Option<BTreeMap<String, DirectoryNode>> = None;

                while let Some(field) = map.next_key::<DirField>()? {
                    match field {
                        DirField::Name => {
                            if name.is_some() {
                                return Err(de::Error::duplicate_field("name"));
                            }
                            name = Some(map.next_value()?);
                        }
                        DirField::Files => {
                            if files.is_some() {
                                return Err(de::Error::duplicate_field("files"));
                            }
                            let parsed: BTreeMap<String, FileEntry> = map.next_value()?;
                            for key in parsed.keys() {
                                if !is_valid_entry_key(key) {
                                    return Err(de::Error::custom(format!(
                                        "invalid file entry key in DirectoryNode: {key:?}"
                                    )));
                                }
                            }
                            files = Some(parsed);
                        }
                        DirField::SubDirectories => {
                            if sub_directories.is_some() {
                                return Err(de::Error::duplicate_field("sub_directories"));
                            }
                            let parsed: BTreeMap<String, DirectoryNode> = map.next_value()?;
                            for key in parsed.keys() {
                                if !is_valid_entry_key(key) {
                                    return Err(de::Error::custom(format!(
                                        "invalid subdirectory key in DirectoryNode: {key:?}"
                                    )));
                                }
                            }
                            sub_directories = Some(parsed);
                        }
                        DirField::Ignore => {
                            let _ = map.next_value::<de::IgnoredAny>()?;
                        }
                    }
                }

                let name = name.ok_or_else(|| de::Error::missing_field("name"))?;
                let files = files.ok_or_else(|| de::Error::missing_field("files"))?;
                let sub_directories =
                    sub_directories.ok_or_else(|| de::Error::missing_field("sub_directories"))?;

                Ok(DirectoryNode {
                    name,
                    files,
                    sub_directories,
                })
            }
        }

        let _guard = SerdeDepthGuard::enter(&SERDE_DE_DEPTH).map_err(|_| {
            de::Error::custom(format!(
                "DirectoryNode serde deserialization exceeded recursion limit ({MAX_SERDE_RECURSION_DEPTH}); use DirectoryNode::from_json_slice for deep trees"
            ))
        })?;

        deserializer.deserialize_map(DirNodeVisitor)
    }
}

fn is_valid_entry_key(key: &str) -> bool {
    !key.is_empty() && key != "." && key != ".." && !key.contains('/') && !key.contains('\0')
}

impl Drop for DirectoryNode {
    fn drop(&mut self) {
        if self.sub_directories.is_empty() {
            return;
        }
        let mut stack: Vec<Self> = std::mem::take(&mut self.sub_directories)
            .into_values()
            .collect();
        while let Some(mut node) = stack.pop() {
            stack.extend(std::mem::take(&mut node.sub_directories).into_values());
        }
    }
}

impl DirectoryNode {
    #[must_use]
    pub const fn new(name: String) -> Self {
        Self {
            name,
            files: BTreeMap::new(),
            sub_directories: BTreeMap::new(),
        }
    }

    pub fn insert_path(&mut self, path_parts: &[&str], entry: impl Into<FileEntry>) {
        let Some((&file_name, dirs)) = path_parts.split_last() else {
            return;
        };

        let mut current = self;
        for &folder in dirs {
            current = current.get_or_create_subdir(folder);
        }

        current.files.insert(file_name.to_string(), entry.into());
    }

    fn get_or_create_subdir(&mut self, folder: &str) -> &mut Self {
        if !self.sub_directories.contains_key(folder) {
            self.sub_directories
                .insert(folder.to_owned(), Self::new(folder.to_owned()));
        }
        self.sub_directories
            .get_mut(folder)
            .expect("subdirectory was just inserted or already existed")
    }

    /// Streams canonical compact JSON for this `DirectoryNode` to `writer` iteratively using an
    /// explicit heap stack (zero call-stack recursion, safe for arbitrarily deep directory trees).
    ///
    /// Produces byte-for-byte identical JSON to `serde_json::to_writer`.
    pub fn write_json_to<W: Write>(&self, mut writer: W) -> Result<(), serde_json::Error> {
        struct WriteFrame<'a> {
            subdirs: std::collections::btree_map::Iter<'a, String, DirectoryNode>,
            first_subdir: bool,
        }

        fn begin_node<W: Write>(
            writer: &mut W,
            node: &DirectoryNode,
        ) -> Result<(), serde_json::Error> {
            writer
                .write_all(b"{\"name\":")
                .map_err(serde_json::Error::io)?;
            serde_json::to_writer(&mut *writer, &node.name)?;
            writer
                .write_all(b",\"files\":")
                .map_err(serde_json::Error::io)?;
            serde_json::to_writer(&mut *writer, &node.files)?;
            writer
                .write_all(b",\"sub_directories\":{")
                .map_err(serde_json::Error::io)?;
            Ok(())
        }

        begin_node(&mut writer, self)?;
        let mut stack = vec![WriteFrame {
            subdirs: self.sub_directories.iter(),
            first_subdir: true,
        }];

        while let Some(top) = stack.last_mut() {
            if let Some((key, child)) = top.subdirs.next() {
                if !top.first_subdir {
                    writer.write_all(b",").map_err(serde_json::Error::io)?;
                }
                top.first_subdir = false;
                serde_json::to_writer(&mut writer, key)?;
                writer.write_all(b":").map_err(serde_json::Error::io)?;
                begin_node(&mut writer, child)?;
                stack.push(WriteFrame {
                    subdirs: child.sub_directories.iter(),
                    first_subdir: true,
                });
            } else {
                writer.write_all(b"}}").map_err(serde_json::Error::io)?;
                let _ = stack.pop();
            }
        }

        Ok(())
    }

    /// Parses a `DirectoryNode` from UTF-8 JSON `bytes` iteratively using an explicit heap stack,
    /// bypassing `serde_json`'s 128-level recursion cap while enforcing [`MAX_DIRECTORY_TREE_DEPTH`]
    /// and validating entry keys.
    pub fn from_json_slice(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        Self::from_json_reader(std::io::Cursor::new(bytes))
    }

    /// Streams and parses a `DirectoryNode` iteratively from any [`std::io::BufRead`] without
    /// buffering the entire JSON payload in memory and without hitting `serde_json`'s 128-level
    /// recursion cap.
    pub fn from_json_reader<R: std::io::BufRead>(mut reader: R) -> Result<Self, serde_json::Error> {
        use serde::de::DeserializeOwned;

        enum FramePhase {
            ObjectFields { first_field: bool },
            SubdirEntries { first_entry: bool },
            AfterChildSubdir,
        }

        struct ParseFrame {
            key_in_parent: Option<String>,
            name: Option<String>,
            files: Option<BTreeMap<String, FileEntry>>,
            sub_directories: Option<BTreeMap<String, DirectoryNode>>,
            phase: FramePhase,
        }

        fn peek_non_ws<R: std::io::BufRead>(reader: &mut R) -> Result<Option<u8>, serde_json::Error> {
            loop {
                let buf = reader.fill_buf().map_err(serde_json::Error::io)?;
                if buf.is_empty() {
                    return Ok(None);
                }
                let ws_len = buf
                    .iter()
                    .take_while(|&&b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
                    .count();
                if ws_len > 0 {
                    reader.consume(ws_len);
                    continue;
                }
                return Ok(Some(buf[0]));
            }
        }

        fn consume_one<R: std::io::BufRead>(reader: &mut R) {
            reader.consume(1);
        }

        fn parse_delimited<R: std::io::BufRead, T: DeserializeOwned>(
            reader: &mut R,
        ) -> Result<T, serde_json::Error> {
            let mut stream = serde_json::Deserializer::from_reader(reader.by_ref()).into_iter::<T>();
            match stream.next() {
                Some(Ok(val)) => Ok(val),
                Some(Err(err)) => Err(err),
                None => Err(de::Error::custom("unexpected end of JSON input")),
            }
        }

        fn skip_json_value<R: std::io::BufRead>(reader: &mut R) -> Result<(), serde_json::Error> {
            match peek_non_ws(reader)? {
                Some(b'"' | b'{' | b'[') => {
                    let _ = parse_delimited::<R, de::IgnoredAny>(reader)?;
                    Ok(())
                }
                Some(_) => {
                    // Read primitive token (`true`/`false`/`null`/number) without consuming the
                    // following delimiter byte (`,`, `}`, `]`, or whitespace).
                    let mut token = Vec::with_capacity(32);
                    loop {
                        let buf = reader.fill_buf().map_err(serde_json::Error::io)?;
                        if buf.is_empty() {
                            break;
                        }
                        let buf_len = buf.len();
                        let end = buf
                            .iter()
                            .position(|&b| {
                                matches!(b, b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n')
                            })
                            .unwrap_or(buf_len);
                        if end > 0 {
                            if token.len().saturating_add(end) > 4096 {
                                return Err(de::Error::custom("oversized primitive JSON token"));
                            }
                            token.extend_from_slice(&buf[..end]);
                            reader.consume(end);
                        }
                        if end < buf_len {
                            break;
                        }
                    }
                    let _ = serde_json::from_slice::<de::IgnoredAny>(&token)?;
                    Ok(())
                }
                None => Err(de::Error::custom("unexpected end of JSON input")),
            }
        }

        if peek_non_ws(&mut reader)? != Some(b'{') {
            return serde_json::from_reader(reader);
        }
        consume_one(&mut reader);

        let mut stack = vec![ParseFrame {
            key_in_parent: None,
            name: None,
            files: None,
            sub_directories: None,
            phase: FramePhase::ObjectFields { first_field: true },
        }];

        loop {
            let Some(top) = stack.last_mut() else {
                return Err(de::Error::custom(
                    "internal parser error: empty stack before root completion",
                ));
            };

            match &mut top.phase {
                FramePhase::ObjectFields { first_field } => {
                    if peek_non_ws(&mut reader)? == Some(b'}') {
                        consume_one(&mut reader);
                        let Some(finished) = stack.pop() else {
                            return Err(de::Error::custom(
                                "internal parser error: empty stack on object close",
                            ));
                        };
                        let name = finished
                            .name
                            .ok_or_else(|| de::Error::missing_field("name"))?;
                        let files = finished
                            .files
                            .ok_or_else(|| de::Error::missing_field("files"))?;
                        let sub_directories = finished
                            .sub_directories
                            .ok_or_else(|| de::Error::missing_field("sub_directories"))?;
                        let node = Self {
                            name,
                            files,
                            sub_directories,
                        };

                        if let Some(parent) = stack.last_mut() {
                            let Some(key) = finished.key_in_parent else {
                                return Err(de::Error::custom(
                                    "internal parser error: non-root frame missing parent key",
                                ));
                            };
                            let Some(parent_subdirs) = parent.sub_directories.as_mut() else {
                                return Err(de::Error::custom(
                                    "internal parser error: parent sub_directories map not initialized",
                                ));
                            };
                            parent_subdirs.insert(key, node);
                            parent.phase = FramePhase::AfterChildSubdir;
                            continue;
                        }

                        if peek_non_ws(&mut reader)?.is_some() {
                            return Err(de::Error::custom("trailing characters after JSON root"));
                        }
                        return Ok(node);
                    }

                    if !*first_field {
                        if peek_non_ws(&mut reader)? != Some(b',') {
                            return Err(de::Error::custom("expected ',' or '}' in DirectoryNode"));
                        }
                        consume_one(&mut reader);
                    }
                    *first_field = false;

                    if peek_non_ws(&mut reader)? != Some(b'"') {
                        return Err(de::Error::custom("expected field name string in DirectoryNode"));
                    }
                    let field_name = parse_delimited::<R, String>(&mut reader)?;
                    if peek_non_ws(&mut reader)? != Some(b':') {
                        return Err(de::Error::custom("expected ':' after field name"));
                    }
                    consume_one(&mut reader);

                    match field_name.as_str() {
                        "name" => {
                            if top.name.is_some() {
                                return Err(de::Error::duplicate_field("name"));
                            }
                            if peek_non_ws(&mut reader)? != Some(b'"') {
                                return Err(de::Error::custom("expected string for 'name'"));
                            }
                            top.name = Some(parse_delimited::<R, String>(&mut reader)?);
                        }
                        "files" => {
                            if top.files.is_some() {
                                return Err(de::Error::duplicate_field("files"));
                            }
                            if peek_non_ws(&mut reader)? != Some(b'{') {
                                return Err(de::Error::custom("expected '{' for 'files' map"));
                            }
                            let parsed_files =
                                parse_delimited::<R, BTreeMap<String, FileEntry>>(&mut reader)?;
                            for key in parsed_files.keys() {
                                if !is_valid_entry_key(key) {
                                    return Err(de::Error::custom(format!(
                                        "invalid file entry key in DirectoryNode: {key:?}"
                                    )));
                                }
                            }
                            top.files = Some(parsed_files);
                        }
                        "sub_directories" => {
                            if top.sub_directories.is_some() {
                                return Err(de::Error::duplicate_field("sub_directories"));
                            }
                            if peek_non_ws(&mut reader)? != Some(b'{') {
                                return Err(de::Error::custom(
                                    "expected '{' for 'sub_directories' map",
                                ));
                            }
                            consume_one(&mut reader);
                            top.sub_directories = Some(BTreeMap::new());
                            top.phase = FramePhase::SubdirEntries { first_entry: true };
                        }
                        _ => {
                            skip_json_value(&mut reader)?;
                        }
                    }
                }
                FramePhase::SubdirEntries { first_entry } => {
                    if peek_non_ws(&mut reader)? == Some(b'}') {
                        consume_one(&mut reader);
                        top.phase = FramePhase::ObjectFields { first_field: false };
                        continue;
                    }

                    if !*first_entry {
                        if peek_non_ws(&mut reader)? != Some(b',') {
                            return Err(de::Error::custom(
                                "expected ',' or '}' in 'sub_directories' map",
                            ));
                        }
                        consume_one(&mut reader);
                    }
                    *first_entry = false;

                    if peek_non_ws(&mut reader)? != Some(b'"') {
                        return Err(de::Error::custom(
                            "expected string key in 'sub_directories' map",
                        ));
                    }
                    let child_key = parse_delimited::<R, String>(&mut reader)?;
                    if !is_valid_entry_key(&child_key) {
                        return Err(de::Error::custom(format!(
                            "invalid subdirectory key in DirectoryNode: {child_key:?}"
                        )));
                    }
                    if top
                        .sub_directories
                        .as_ref()
                        .is_some_and(|m| m.contains_key(&child_key))
                    {
                        return Err(de::Error::custom(format!(
                            "duplicate subdirectory key in DirectoryNode: {child_key:?}"
                        )));
                    }

                    if peek_non_ws(&mut reader)? != Some(b':') {
                        return Err(de::Error::custom("expected ':' after subdirectory key"));
                    }
                    consume_one(&mut reader);
                    if peek_non_ws(&mut reader)? != Some(b'{') {
                        return Err(de::Error::custom(
                            "expected '{' for child DirectoryNode object",
                        ));
                    }
                    consume_one(&mut reader);

                    if stack.len() >= MAX_DIRECTORY_TREE_DEPTH {
                        return Err(de::Error::custom(format!(
                            "directory tree exceeds maximum supported depth ({MAX_DIRECTORY_TREE_DEPTH})"
                        )));
                    }

                    stack.push(ParseFrame {
                        key_in_parent: Some(child_key),
                        name: None,
                        files: None,
                        sub_directories: None,
                        phase: FramePhase::ObjectFields { first_field: true },
                    });
                }
                FramePhase::AfterChildSubdir => {
                    top.phase = FramePhase::SubdirEntries { first_entry: false };
                }
            }
        }
    }

    #[must_use]
    pub fn build_tree(start_path: &str, file_list: &[FileInfo]) -> Self {
        let mut root = Self::new(start_path.to_string());
        let base_path = Path::new(start_path);
        let mut parts_buf: Vec<Cow<'_, str>> = Vec::new();

        for file in file_list {
            let full_path = Path::new(file.get_path());
            let relative_path = full_path.strip_prefix(base_path).unwrap_or(full_path);

            parts_buf.clear();
            for component in relative_path.components() {
                if let Component::Normal(part) = component {
                    parts_buf.push(part.to_string_lossy());
                }
            }

            if parts_buf.is_empty()
                && let Some(name) = full_path.file_name()
            {
                parts_buf.push(name.to_string_lossy());
            }

            let Some((file_name, dirs)) = parts_buf.split_last() else {
                continue;
            };

            let mut current = &mut root;
            for folder in dirs {
                current = current.get_or_create_subdir(folder.as_ref());
            }

            current
                .files
                .insert(file_name.as_ref().to_owned(), FileEntry::from_file_info(file));
        }

        root
    }

    /// Returns the total known file size in bytes across this directory and all subdirectories.
    #[must_use]
    pub fn total_size(&self) -> u64 {
        let mut total = 0u64;
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            for entry in node.files.values() {
                if let Some(size) = entry.size {
                    total = total.saturating_add(size);
                }
            }
            stack.extend(node.sub_directories.values());
        }
        total
    }

    /// Returns the total known file size in bytes across all successfully hashed files
    /// in this directory and all subdirectories.
    #[must_use]
    pub fn hashed_size(&self) -> u64 {
        let mut total = 0u64;
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            for entry in node.files.values() {
                if entry.is_ok()
                    && let Some(size) = entry.size
                {
                    total = total.saturating_add(size);
                }
            }
            stack.extend(node.sub_directories.values());
        }
        total
    }

    /// Returns the total number of file entries (both hashed and errored) in this subtree.
    #[must_use]
    pub fn file_count(&self) -> usize {
        let mut count = 0usize;
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            count = count.saturating_add(node.files.len());
            stack.extend(node.sub_directories.values());
        }
        count
    }

    /// Returns the number of successfully hashed file entries in this subtree.
    #[must_use]
    pub fn hashed_file_count(&self) -> usize {
        let mut count = 0usize;
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            let ok_count = node.files.values().filter(|entry| entry.is_ok()).count();
            count = count.saturating_add(ok_count);
            stack.extend(node.sub_directories.values());
        }
        count
    }

    /// Returns the number of errored file entries in this subtree.
    #[must_use]
    pub fn error_count(&self) -> usize {
        let mut count = 0usize;
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            let err_count = node.files.values().filter(|entry| entry.is_err()).count();
            count = count.saturating_add(err_count);
            stack.extend(node.sub_directories.values());
        }
        count
    }

    /// Computes all file counts and byte totals across this subtree in a single stack-safe pass.
    #[must_use]
    pub fn summary_counts(&self) -> DirectoryTreeCounts {
        let mut counts = DirectoryTreeCounts::default();
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            counts.file_count = counts.file_count.saturating_add(node.files.len());
            for entry in node.files.values() {
                if let Some(size) = entry.size {
                    counts.total_size = counts.total_size.saturating_add(size);
                    if entry.is_ok() {
                        counts.hashed_size = counts.hashed_size.saturating_add(size);
                    }
                }
                if entry.is_ok() {
                    counts.hashed_file_count = counts.hashed_file_count.saturating_add(1);
                } else {
                    counts.error_count = counts.error_count.saturating_add(1);
                }
            }
            stack.extend(node.sub_directories.values());
        }
        counts
    }

    /// Looks up a file entry by canonical relative path (accepting both `/` and `\` separators).
    #[must_use]
    pub fn find_file(&self, relative_path: &str) -> Option<&FileEntry> {
        // Try exact POSIX `/`-separated lookup first so valid Unix filenames containing `\`
        // resolve without misinterpreting `\` as a directory separator.
        if relative_path.contains('\\')
            && let Some(found) = self.find_file_by_sep(relative_path, &['/'])
        {
            return Some(found);
        }
        self.find_file_by_sep(relative_path, &['/', '\\'])
    }

    fn find_file_by_sep(&self, relative_path: &str, seps: &[char]) -> Option<&FileEntry> {
        let mut iter = relative_path
            .split(seps)
            .filter(|segment| !segment.is_empty() && *segment != ".");
        let file_name = iter.next_back()?;
        let mut current = self;
        for dir in iter {
            if dir == ".." {
                return None;
            }
            current = current.sub_directories.get(dir)?;
        }
        if file_name == ".." {
            return None;
        }
        current.files.get(file_name)
    }

    /// Looks up a subdirectory by relative path (accepting both `/` and `\` separators).
    /// Returns `Some(self)` for `""`, `"."`, or `"/"`.
    #[must_use]
    pub fn find_directory(&self, relative_path: &str) -> Option<&Self> {
        if relative_path.contains('\\')
            && let Some(found) = self.find_directory_by_sep(relative_path, &['/'])
        {
            return Some(found);
        }
        self.find_directory_by_sep(relative_path, &['/', '\\'])
    }

    fn find_directory_by_sep(&self, relative_path: &str, seps: &[char]) -> Option<&Self> {
        let mut current = self;
        for dir in relative_path
            .split(seps)
            .filter(|segment| !segment.is_empty() && *segment != ".")
        {
            if dir == ".." {
                return None;
            }
            current = current.sub_directories.get(dir)?;
        }
        Some(current)
    }
}
