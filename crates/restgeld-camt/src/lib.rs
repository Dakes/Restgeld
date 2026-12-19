//! Reading ISO 20022 bank statements (camt.052 reports and camt.053 statements) for restgeld.

mod input;
mod parse;

pub use input::{
    InputDocument, InputError, InputFailure, Inputs, OtherFormat, Skipped, add_bytes, decode_xml, other_format,
    read_paths,
};
pub use parse::{CamtError, Statement, parse_document};
