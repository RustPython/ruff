use ruff_python_ast::{PySourceType, PythonVersion};

use crate::{AsMode, Mode};

/// Options for controlling how a source file is parsed.
///
/// You can construct a [`ParseOptions`] directly from a [`Mode`]:
///
/// ```
/// use ruff_python_parser::{Mode, ParseOptions};
///
/// let options = ParseOptions::from(Mode::Module);
/// ```
///
/// or from a [`PySourceType`]
///
/// ```
/// use ruff_python_ast::PySourceType;
/// use ruff_python_parser::ParseOptions;
///
/// let options = ParseOptions::from(PySourceType::Python);
/// ```
#[derive(Clone, Debug)]
pub struct ParseOptions {
    /// Specify the mode in which the code will be parsed.
    pub(crate) mode: Mode,
    pub(crate) dont_imply_dedent: bool,
    pub(crate) preserve_error_order: bool,
    /// Target version for detecting version-related syntax errors.
    pub(crate) target_version: PythonVersion,
}

impl ParseOptions {
    /// In single-input mode, do not close a suite on an implied newline.
    #[must_use]
    pub fn with_dont_imply_dedent(mut self, dont_imply_dedent: bool) -> Self {
        self.dont_imply_dedent = dont_imply_dedent;
        self
    }

    /// Keep the grammar's discovery order before merging tokenizer errors.
    /// The default is source order for diagnostic consumers.
    #[must_use]
    pub fn with_preserved_error_order(mut self) -> Self {
        self.preserve_error_order = true;
        self
    }

    #[must_use]
    pub fn with_target_version(mut self, target_version: PythonVersion) -> Self {
        self.target_version = target_version;
        self
    }

    pub fn target_version(&self) -> PythonVersion {
        self.target_version
    }
}

impl From<Mode> for ParseOptions {
    fn from(mode: Mode) -> Self {
        Self {
            mode,
            dont_imply_dedent: false,
            preserve_error_order: false,
            target_version: PythonVersion::default(),
        }
    }
}

impl From<PySourceType> for ParseOptions {
    fn from(source_type: PySourceType) -> Self {
        Self {
            mode: source_type.as_mode(),
            dont_imply_dedent: false,
            preserve_error_order: false,
            target_version: PythonVersion::default(),
        }
    }
}
