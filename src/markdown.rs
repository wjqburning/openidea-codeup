//! Shared, non-navigating Markdown for MR descriptions, comments and editor previews.
use crate::{ResultOf, model::Comment, tr};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};
use serde_json::Value;

pub(crate) fn render(text: &str) -> ResultOf<String> {
    if text.chars().count() > crate::api::MAX_COMMENT_CHARS {
        return Err(tr(
            "Markdown preview supports up to 65,535 characters.",
            "Markdown 预览最多支持 65,535 个字符。",
        )
        .into());
    }
    let mut output = String::new();
    html::push_html(&mut output, events(text));
    Ok(output)
}

fn events(text: &str) -> impl Iterator<Item = Event<'_>> {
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
    Parser::new_ext(text, extensions)
        .into_offset_iter()
        .filter_map(move |(event, range)| match event {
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
        })
}

impl Comment {
    // The Codeup editor stores literal text in JsonML. Its parallel htmlValue
    // is untrusted and must never be inserted into the WebView.
    pub(crate) fn rich_text(&self) -> Option<String> {
        let raw = self.content.trim_start();
        if !raw.starts_with('{') {
            return None;
        }
        let envelope: Value = serde_json::from_str(raw).ok()?;
        let root = envelope.get("jsonMLValue")?;
        if root.get(0)?.as_str()? != "root" || !envelope.get("htmlValue")?.is_string() {
            return None;
        }
        let mut output = String::new();
        append_jsonml(root, &mut output)?;
        let text = output.trim_end_matches('\n');
        (!text.is_empty()).then(|| text.to_owned())
    }

    pub(crate) fn plain_text(&self) -> String {
        if let Some(text) = self.rich_text() {
            return text;
        }
        let mut output = String::new();
        for event in events(&self.content) {
            match event {
                Event::Text(s) | Event::Code(s) => output.push_str(&s),
                Event::SoftBreak | Event::HardBreak => output.push('\n'),
                Event::Start(Tag::Item) => output.push_str("• "),
                Event::TaskListMarker(done) => output.push_str(if done { "[x] " } else { "[ ] " }),
                Event::End(TagEnd::TableCell) => output.push('\t'),
                Event::End(
                    TagEnd::Paragraph
                    | TagEnd::Item
                    | TagEnd::Heading(_)
                    | TagEnd::CodeBlock
                    | TagEnd::TableHead
                    | TagEnd::TableRow,
                ) if !output.ends_with('\n') => output.push('\n'),
                _ => {}
            }
        }
        output.truncate(output.trim_end().len());
        output
    }
}

fn append_jsonml(node: &Value, output: &mut String) -> Option<()> {
    if let Some(text) = node.as_str() {
        output.push_str(text);
        return Some(());
    }
    let [tag, attrs, children @ ..] = node.as_array()?.as_slice() else {
        return None;
    };
    let tag = tag.as_str()?;
    attrs.as_object()?;
    for child in children {
        append_jsonml(child, output)?;
    }
    if matches!(tag, "p" | "br" | "li" | "div") {
        output.push('\n');
    }
    Some(())
}
