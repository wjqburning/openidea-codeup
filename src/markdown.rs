//! Shared, non-navigating Markdown for MR descriptions, comments and editor previews.
use crate::{ResultOf, tr};

pub(crate) fn render(text: &str) -> ResultOf<String> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};
    if text.chars().count() > crate::api::MAX_COMMENT_CHARS {
        return Err(tr(
            "Markdown preview supports up to 65,535 characters.",
            "Markdown 预览最多支持 65,535 个字符。",
        )
        .into());
    }
    let extensions =
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    // Template hints are Markdown comments. Block comments can span multiple HTML events.
    let is_comment = |source: &str| {
        source
            .trim()
            .strip_prefix("<!--")
            .and_then(|body| body.split_once("-->"))
            .is_some_and(|(_, rest)| rest.trim().is_empty())
    };
    let mut comment_block = false;
    let events = Parser::new_ext(text, extensions)
        .into_offset_iter()
        .filter_map(|(event, range)| match event {
            Event::Start(Tag::HtmlBlock) => {
                comment_block = is_comment(&text[range]);
                Some(event)
            }
            Event::Html(_) if comment_block => None,
            Event::InlineHtml(ref source) if is_comment(source) => None,
            // Preview untrusted text without running HTML, loading images, or navigating to links.
            Event::Html(source) | Event::InlineHtml(source) => Some(Event::Text(source)),
            Event::Start(Tag::Link { .. }) => {
                Some(Event::InlineHtml(r#"<span class="markdown-link">"#.into()))
            }
            Event::End(TagEnd::Link) => Some(Event::InlineHtml("</span>".into())),
            Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => None,
            event => Some(event),
        });
    let mut output = String::new();
    html::push_html(&mut output, events);
    Ok(output)
}
