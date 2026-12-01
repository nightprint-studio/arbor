//! Where a command is written, and what that says of the shapes: the ones it hides, how near and how often the project
//! writes each.

use crate::templates::{is_test_path, Shape};

/// Where a command is written: its file, and whether that file is held out (a measurement: the shapes written only there
/// do not exist, and the file does not make a shape local).
#[derive(Debug, Clone, Copy, Default)]
pub struct Site<'a> {
    pub file: Option<&'a str>,
    pub held_out: bool,
    /// Settings › Java › Code Style for `file`: how the code the command writes declares its locals and parameters.
    pub style: bennu_java::prelude::JavaCodeStyle,
}

impl<'a> Site<'a> {
    /// The command written in `file`.
    pub fn at(file: &'a str) -> Self {
        Site { file: Some(file), held_out: false, style: Default::default() }
    }

    /// The command written in `file`, with the file's own shapes left out.
    pub fn held_out(file: &'a str) -> Self {
        Site { file: Some(file), held_out: true, style: Default::default() }
    }

    /// The same site, with the code written as `style` says.
    pub fn styled(self, style: bennu_java::prelude::JavaCodeStyle) -> Self {
        Site { style, ..self }
    }

    /// Whether the command is typed in a test: there the tests' own ways count too.
    pub fn in_test(&self) -> bool {
        self.file.is_some_and(is_test_path)
    }

    pub(super) fn hides(&self, shape: &Shape) -> bool {
        // a call only tests write is not offered to the code under test
        if !shape.synthetic && !self.in_test() && !shape.files.is_empty() && shape.files.keys().all(|f| is_test_path(f)) {
            return true;
        }
        self.held_out && self.file.is_some_and(|f| !shape.files.is_empty() && shape.files.keys().all(|x| x == f))
    }

    /// How the project writes a shape: how often, in how many files, how near; a declared shape under every written one. A
    /// file held out does not count.
    pub(super) fn weight(&self, shape: &Shape) -> f32 {
        if shape.synthetic {
            return -1.0;
        }
        // what does not count: the file held out, and — for the code under test — the tests
        let counted = |f: &String| !(self.held_out && self.file == Some(f.as_str())) && (self.in_test() || !is_test_path(f));
        let files = shape.files.keys().filter(|f| counted(f)).count();
        let count = shape.files.iter().filter(|(f, _)| counted(f)).map(|(_, n)| *n).sum::<usize>() as f32;
        count.ln_1p() * 0.5 + files.min(5) as f32 * 0.2 + self.closeness(shape)
    }

    /// How near the command a shape is written: in this very file, or in its package (the same folder).
    fn closeness(&self, shape: &Shape) -> f32 {
        let Some(here) = self.file else { return 0.0 };
        let folder = |f: &str| f.rsplit_once(['/', '\\']).map_or(String::new(), |x| x.0.to_string());
        shape
            .files
            .keys()
            .filter(|f| !(self.held_out && f.as_str() == here))
            .map(|f| if f == here { 0.6 } else if folder(f) == folder(here) { 0.3 } else { 0.0 })
            .fold(0.0, f32::max)
    }
}

pub(super) fn is_test_path_of(file: &str) -> bool {
    is_test_path(file)
}
