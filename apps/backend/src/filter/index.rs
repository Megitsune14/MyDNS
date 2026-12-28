use std::io::{self, BufRead};

const EXACT: u8 = 1;
const WILDCARD: u8 = 2;
const ENTRY_HEADER: usize = 2;
const MAX_DOMAIN_LEN: usize = 253;
const MIN_TABLE_LEN: usize = 16;

#[derive(Default)]
pub struct DomainIndex {
    arena: Box<[u8]>,
    table: Box<[u32]>,
    len: usize,
}

impl DomainIndex {
    pub fn blocks(&self, domain: &str) -> bool {
        if self.table.is_empty() {
            return false;
        }
        let bytes = domain.as_bytes();
        let mut hash = Hash::new();
        let mut labels = 0;
        for start in (0..bytes.len()).rev() {
            if bytes[start] == b'.' {
                hash.add(b'.');
                continue;
            }
            hash.add(bytes[start]);
            if start > 0 && bytes[start - 1] != b'.' {
                continue;
            }
            labels += 1;
            let Some(offset) = self.find(&bytes[start..], hash.finish()) else {
                continue;
            };
            let flags = self.arena[offset];
            if flags & WILDCARD != 0 || flags & EXACT != 0 && (labels > 1 || start == 0) {
                return true;
            }
        }
        false
    }

    fn find(&self, domain: &[u8], hash: u64) -> Option<usize> {
        find_slot(&self.arena, &self.table, domain, hash).ok()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn memory_usage(&self) -> usize {
        self.arena.len() + size_of_val(&*self.table)
    }
}

pub struct IndexBuilder {
    arena: Vec<u8>,
    table: Vec<u32>,
    entries: usize,
    len: usize,
}

impl Default for IndexBuilder {
    fn default() -> Self {
        Self {
            arena: Vec::new(),
            table: vec![0; MIN_TABLE_LEN],
            entries: 0,
            len: 0,
        }
    }
}

impl IndexBuilder {
    pub fn insert(&mut self, entry: &str) {
        let (domain, flag) = match entry.strip_prefix("*.") {
            Some(suffix) => (suffix.as_bytes(), WILDCARD),
            None => (entry.as_bytes(), EXACT),
        };
        if domain.is_empty() || domain.len() > MAX_DOMAIN_LEN {
            return;
        }
        match find_slot(&self.arena, &self.table, domain, hash(domain)) {
            Ok(offset) => {
                let flags = &mut self.arena[offset];
                self.len += usize::from(*flags & flag == 0);
                *flags |= flag;
            }
            Err(slot) => {
                let Ok(reference) = u32::try_from(self.arena.len() + 1) else {
                    return;
                };
                self.table[slot] = reference;
                self.arena.extend_from_slice(&[flag, domain.len() as u8]);
                self.arena.extend_from_slice(domain);
                self.entries += 1;
                self.len += 1;
                if self.entries * 4 > self.table.len() * 3 {
                    self.grow();
                }
            }
        }
    }

    pub fn insert_lines(&mut self, mut reader: impl BufRead) -> io::Result<()> {
        let mut line = String::new();
        while reader.read_line(&mut line)? > 0 {
            self.insert(line.trim_end());
            line.clear();
        }
        Ok(())
    }

    fn grow(&mut self) {
        let mut table = vec![0; self.table.len() * 2];
        let mut offset = 0;
        while offset < self.arena.len() {
            let domain = domain_at(&self.arena, offset);
            let mut slot = first_slot(hash(domain), table.len());
            while table[slot] != 0 {
                slot = (slot + 1) % table.len();
            }
            table[slot] = offset as u32 + 1;
            offset += ENTRY_HEADER + domain.len();
        }
        self.table = table;
    }

    pub fn build(self) -> DomainIndex {
        DomainIndex {
            arena: self.arena.into(),
            table: self.table.into(),
            len: self.len,
        }
    }
}

fn domain_at(arena: &[u8], offset: usize) -> &[u8] {
    let start = offset + ENTRY_HEADER;
    &arena[start..start + usize::from(arena[offset + 1])]
}

fn first_slot(hash: u64, table_len: usize) -> usize {
    hash as usize & (table_len - 1)
}

fn find_slot(arena: &[u8], table: &[u32], domain: &[u8], hash: u64) -> Result<usize, usize> {
    let mut slot = first_slot(hash, table.len());
    loop {
        let Some(offset) = table[slot].checked_sub(1) else {
            return Err(slot);
        };
        let offset = offset as usize;
        if domain_at(arena, offset) == domain {
            return Ok(offset);
        }
        slot = (slot + 1) & (table.len() - 1);
    }
}

struct Hash(u64);

impl Hash {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn add(&mut self, byte: u8) {
        self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }

    fn finish(&self) -> u64 {
        let mixed = (self.0 ^ self.0 >> 32).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        mixed ^ mixed >> 32
    }
}

fn hash(domain: &[u8]) -> u64 {
    let mut hash = Hash::new();
    for &byte in domain.iter().rev() {
        hash.add(byte);
    }
    hash.finish()
}
