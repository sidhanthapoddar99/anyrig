//! Lines of a script that call its functions with names.

use crate::script::quoted;

/// How many names one program gets at once.
const AT_ONCE: usize = 256;
/// How many bytes of names one program gets at once.
const LONGEST: usize = 48 * 1024;

/// Calls of the script's functions, each with as many names as a program takes at once.
pub(super) struct Calls {
    pub(super) text: Vec<u8>,
    begin: Vec<u8>,
    names: Vec<u8>,
    count: usize,
}

impl Calls {
    pub(super) fn new() -> Self {
        Self {
            text: Vec::new(),
            begin: Vec::new(),
            names: Vec::new(),
            count: 0,
        }
    }

    /// One more name for a call that begins like this. `number` stands before it where there is one.
    pub(super) fn add(&mut self, begin: &[u8], number: Option<usize>, name: &[u8]) {
        // The checksum of a name with a line break may stand on two lines, so it gets a program of its own.
        let is_alone = name.contains(&b'\n');
        if self.begin != begin || is_alone {
            self.end();
            self.begin = begin.to_vec();
        }
        if let Some(number) = number {
            self.names.extend(format!(" {number}").bytes());
        }
        self.names.push(b' ');
        self.names.extend(quoted(name));
        self.count += 1;
        if is_alone || self.count >= AT_ONCE || self.names.len() >= LONGEST {
            self.end();
        }
    }

    pub(super) fn end(&mut self) {
        if self.count > 0 {
            self.text.append(&mut self.begin.clone());
            self.text.append(&mut self.names);
            self.text.push(b'\n');
        }
        self.names.clear();
        self.begin.clear();
        self.count = 0;
    }

    pub(super) fn done(mut self) -> Vec<u8> {
        self.end();
        self.text
    }
}
