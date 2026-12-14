pub mod html;
pub mod html_crypto;
mod html_template;
pub mod markdown;

pub use html::{
    HTML_FILE_EXTENSION, HtmlExportStats, HtmlReportOptions, HtmlReportTheme,
    export_html_report_to_file, render_html_report, validate_html_destination_path,
    write_html_report,
};
pub use html_crypto::{
    HTML_ENVELOPE_CIPHER, HTML_ENVELOPE_KDF, HTML_ENVELOPE_VERSION,
    HTML_REPORT_DEFAULT_PBKDF2_ITERATIONS, HTML_REPORT_MAX_PBKDF2_ITERATIONS,
    HTML_REPORT_MIN_PBKDF2_ITERATIONS, HtmlEncryptedEnvelope, build_html_envelope_aad,
    decrypt_html_payload, derive_pbkdf2_hmac_sha256_key, encrypt_html_payload,
};
pub use markdown::{
    DEFAULT_SHORT_HASH_LEN, MARKDOWN_FILE_EXTENSION, MarkdownChangelogOptions,
    MarkdownExportLocale, MarkdownExportStats, export_markdown_changelog_to_file,
    render_markdown_changelog, validate_markdown_destination_path, write_markdown_changelog,
};
