mod audit;
mod block_kind;
mod block_role;
mod chunks;
mod code_fences;
mod document_info;
mod error;
mod geometry;
mod left_out;
mod math_alphabet;
mod math_tex;
mod options;
mod page_marks;
mod page_signals;
mod process;
mod progress;
mod records;
mod request;
mod roman_numerals;
mod sign_shape;
mod sizes;
mod structure_words;
mod structured_document;
mod timings;
mod typography;

pub use audit::*;
pub use block_kind::BlockKind;
pub use block_role::{BlockRole, NoTitle};
pub use chunks::*;
pub use code_fences::{
    CodeFences, FenceLine, backtick_run, closing_fence, fence_enclosing, is_numbered_algorithm,
};
pub use document_info::DocumentInfo;
pub use error::Error;
pub use geometry::{Bbox, bbox_contains, bbox_intersection, bbox_union};
pub use left_out::{LeftOutLine, LeftOutReason};
pub use math_alphabet::{MathAlphabet, math_letter_latex, unstyled_char};
pub use math_tex::{
    OPERATOR_NAMES, escaped_text, first_relation, first_sign, is_binary_operator, is_relation,
    last_sign, letters_shown, raised_digit, tex_accent, tex_of_text, tex_symbol,
    with_plain_fractions, without_nested_small_fractions,
};
pub use options::{DEFAULT_CHUNK_MAX_TOKENS, Mode, OcrBackend, OcrMode, Options, UnknownChoice};
pub use page_marks::{marked_page, page_mark};
pub use page_signals::*;
pub use process::{full_path, run_bounded};
pub use progress::{listen_to_progress, tell_progress};
pub use records::*;
pub use request::*;
pub use roman_numerals::roman_numeral_value;
pub use sign_shape::SignShape;
pub use sizes::{DEFAULT_BODY_SIZE, body_size_at, median, weighted_median};
pub use structure_words::{
    Division, goes_on_as_a_sentence, has_caption_label, has_table_caption_label,
    is_back_matter_title, is_contents_title, is_front_matter_title, is_index_title,
    is_short_for_a_division, opening_division, opens_a_caption, opens_a_figure_caption,
    opens_a_numbered_caption, plain_letters,
};
pub use structured_document::*;
pub use timings::{PhaseTiming, phase_timings_are_shown, show_phase_timings};
pub use typography::{
    BULLET_GLYPHS, SCRIPT_MAX_SIZE_RATIO, control_char_text, ends_with_page_reference,
    is_bullet_glyph, is_full_stop, is_item_sign, is_list_marker_glyph, is_page_reference,
    is_page_reference_list, needs_space_between, split_list_marker, starts_with_list_marker,
    trim_closing_marks, writes_without_spaces,
};

#[cfg(test)]
mod tests;
