//! The calls a sequence is made of, drawn from a seed so a run repeats and an
//! older commit can be held to the same one.

/// How many descriptors a sequence holds at once.
pub const SLOTS: usize = 4;

/// The modified time a call sets, seconds past the Unix epoch.
pub const UTIME_SECONDS: i64 = 1;

/// One call, made alike through the VFS and through Linux. A path call starts
/// from the root, or from the descriptor `base` names.
#[derive(Clone, Debug)]
pub enum Call {
    Open(Open),
    Close(usize),
    Read(usize, usize),
    Write(usize, usize),
    Pread(usize, usize, u64),
    Pwrite(usize, usize, u64),
    Seek(usize, i64, u8),
    Truncate(usize, u64),
    Fstat(usize),
    Fsync(usize),
    Readdir(usize),
    Stat {
        base: Option<usize>,
        path: String,
        follow: bool,
    },
    Utimes {
        base: Option<usize>,
        path: String,
        follow: bool,
    },
    Mkdir(Option<usize>, String),
    Rmdir(Option<usize>, String),
    Unlink(Option<usize>, String),
    Rename(Option<usize>, String, String),
}

/// What an open asks for, and the descriptor it lands in.
#[derive(Clone, Debug, Default)]
pub struct Open {
    pub base: Option<usize>,
    pub path: String,
    pub read: bool,
    pub write: bool,
    pub create: bool,
    pub exclusive: bool,
    pub truncate: bool,
    pub append: bool,
    pub directory: bool,
    pub nofollow: bool,
    pub slot: usize,
}

impl Call {
    /// The call's name, which a difference and a coverage count are kept by.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Open(_) => "Open",
            Self::Close(_) => "Close",
            Self::Read(..) => "Read",
            Self::Write(..) => "Write",
            Self::Pread(..) => "Pread",
            Self::Pwrite(..) => "Pwrite",
            Self::Seek(..) => "Seek",
            Self::Truncate(..) => "Truncate",
            Self::Utimes { .. } => "Utimes",
            Self::Fstat(_) => "Fstat",
            Self::Fsync(_) => "Fsync",
            Self::Readdir(_) => "Readdir",
            Self::Stat { .. } => "Stat",
            Self::Mkdir(..) => "Mkdir",
            Self::Rmdir(..) => "Rmdir",
            Self::Unlink(..) => "Unlink",
            Self::Rename(..) => "Rename",
        }
    }
}

/// The place of `SEEK_DATA` among the whences a seek names by number.
pub const DATA: u8 = 3;

/// The bytes a write of `len` carries.
pub fn payload(len: usize) -> &'static [u8] {
    &b"WXYZ"[..len.min(4)]
}

/// A small generator, so a seed names the same sequence on every toolchain.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut rng = Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            rng.next();
        }
        rng
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn random_below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    fn random_index(&mut self, bound: usize) -> usize {
        let bound = u64::try_from(bound).expect("a bound within u64");
        usize::try_from(self.random_below(bound)).expect("an index below a usize bound")
    }

    fn random_ratio(&mut self, numerator: u64, denominator: u64) -> bool {
        self.random_below(denominator) < numerator
    }

    fn choose_path(&mut self, paths: &[String]) -> String {
        paths[self.random_index(paths.len())].clone()
    }

    /// A position on either side of one of a file's first page boundaries.
    fn random_position(&mut self) -> u64 {
        (self.random_below(4) * 4096 + self.random_below(8)).saturating_sub(4)
    }

    /// A sequence over one file, open to read and write, that leaves holes in it.
    pub fn sparse_sequence(&mut self, path: &str, longest: u64) -> Vec<Call> {
        let open = Call::Open(Open {
            path: path.to_string(),
            read: true,
            write: true,
            ..Open::default()
        });
        let length = 1 + self.random_below(longest);
        let calls = (0..length).map(|_| match self.random_below(4) {
            0 => Call::Pwrite(0, 1 + self.random_index(3), self.random_position()),
            1 => Call::Truncate(0, self.random_position()),
            2 => Call::Pread(0, self.random_index(8), self.random_position()),
            _ => {
                let offset = i64::try_from(self.random_position()).expect("a position");
                Call::Seek(0, offset, DATA)
            }
        });
        std::iter::once(open).chain(calls).collect()
    }

    /// The next call of a sequence over `paths`.
    pub fn call(&mut self, paths: &[String]) -> Call {
        let slot = self.random_index(SLOTS);
        let base = self.random_ratio(25, 100).then(|| self.random_index(SLOTS));
        match self.random_below(100) {
            0..=27 => Call::Open(Open {
                base,
                path: self.choose_path(paths),
                read: self.random_ratio(70, 100),
                write: self.random_ratio(45, 100),
                create: self.random_ratio(30, 100),
                exclusive: self.random_ratio(10, 100),
                truncate: self.random_ratio(10, 100),
                append: self.random_ratio(12, 100),
                directory: self.random_ratio(12, 100),
                nofollow: self.random_ratio(15, 100),
                slot,
            }),
            28..=32 => Call::Close(slot),
            33..=38 => Call::Read(slot, self.random_index(8)),
            39..=45 => Call::Write(slot, self.random_index(4)),
            46..=48 => Call::Pread(slot, self.random_index(8), self.random_below(10)),
            49..=51 => Call::Pwrite(slot, self.random_index(4), self.random_below(10)),
            52..=54 => Call::Seek(
                slot,
                i64::try_from(self.random_below(14)).expect("below 14") - 4,
                u8::try_from(self.random_below(3)).expect("below 3"),
            ),
            55..=58 => Call::Truncate(slot, self.random_below(12)),
            59..=62 => Call::Fstat(slot),
            63..=64 => Call::Fsync(slot),
            65..=68 => Call::Readdir(slot),
            69..=73 => Call::Stat {
                base,
                path: self.choose_path(paths),
                follow: self.random_ratio(50, 100),
            },
            74..=79 => Call::Mkdir(base, self.choose_path(paths)),
            80..=85 => Call::Rmdir(base, self.choose_path(paths)),
            86..=89 => Call::Unlink(base, self.choose_path(paths)),
            90..=91 => Call::Utimes {
                base,
                path: self.choose_path(paths),
                follow: self.random_ratio(50, 100),
            },
            _ => Call::Rename(base, self.choose_path(paths), self.choose_path(paths)),
        }
    }
}
