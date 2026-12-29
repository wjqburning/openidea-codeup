use super::*;
use crate::model::TextPair;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DiffQuery {
    pub number: u64,
    pub page: Option<usize>,
    path: String,
    from_patch_set_id: Option<String>,
    to_patch_set_id: Option<String>,
    start_line: Option<u32>,
    end_line: Option<u32>,
    side: Option<ReviewSide>,
    context: Option<u32>,
}

impl DiffQuery {
    pub fn validate(&self) -> ResultOf<()> {
        review::validate_ids(
            self.from_patch_set_id.as_deref(),
            self.to_patch_set_id.as_deref(),
        )?;
        if !valid_path(&self.path)
            || self.start_line.unwrap_or(1) == 0
            || self.end_line.unwrap_or(u32::MAX) < self.start_line.unwrap_or(1)
            || self.context.is_some_and(|n| n > 20)
        {
            return Err("Invalid path, line range or context".into());
        }
        Ok(())
    }

    pub async fn render(
        &self,
        data: &mut Value,
        api: &Api,
        mr: &Mr,
        io: &Read,
        page: usize,
    ) -> ResultOf<()> {
        let pair = review::comparison(
            &api.read_patches(io, mr).await?,
            self.from_patch_set_id.as_deref(),
            self.to_patch_set_id.as_deref(),
        )?;
        review::describe(data, &pair);
        let change = review::changed_file(api, io, mr, &pair, &self.path).await?;
        data["file"] = review::file(&change);
        if change.is_binary {
            paginate(data, page, &[] as &[Value], Value::clone);
            return Ok(());
        }
        let text = api.diff(mr, pair.range(), &change)?;
        self.lines(data, &text, page)
    }

    fn lines(&self, data: &mut Value, text: &TextPair, page: usize) -> ResultOf<()> {
        const LINES: usize = 200;
        let left = text.left.as_deref().unwrap_or_default();
        let right = text.right.as_deref().unwrap_or_default();
        let context = self.context.unwrap_or(3);
        let range = self.start_line.unwrap_or(1)..=self.end_line.unwrap_or(u32::MAX);
        let mut total = 0;
        let mut items = Vec::new();
        let mut bytes = 0;
        let window = (page - 1) * LINES..page * LINES;
        let mut emit = |kind: &str, l: Option<u32>, r: Option<u32>, line: &str| -> ResultOf<()> {
            if self.start_line.is_some() || self.end_line.is_some() {
                let n = if self.side == Some(ReviewSide::Left) {
                    l
                } else {
                    r
                };
                if n.is_none_or(|n| !range.contains(&n)) {
                    return Ok(());
                }
            }
            if window.contains(&total) {
                bytes += line.len();
                if bytes > 1 << 20 {
                    return Err("Diff page too large. Narrow the line range.".into());
                }
                items.push(json!({"kind":kind,"leftLine":l,"rightLine":r,"text":line}));
            }
            total += 1;
            Ok(())
        };
        // Walk both snapshots once. Context shared by adjacent hunks is emitted only once.
        let mut before = left.split_inclusive('\n');
        let mut after = right.split_inclusive('\n');
        let (mut l, mut r) = (0, 0);
        let mut trailing = 0;
        for [a, b, c, d] in crate::diff::hunks(left, right) {
            while l < a {
                let row = before.next().ok_or("Missing left context")?;
                after.next().ok_or("Missing right context")?;
                if l < trailing || a - l <= context {
                    emit("context", Some(l + 1), Some(r + 1), row)?;
                }
                l += 1;
                r += 1;
            }
            if r != c {
                return Err("Invalid diff bounds".into());
            }
            while l < b {
                l += 1;
                emit(
                    "delete",
                    Some(l),
                    None,
                    before.next().ok_or("Missing deletion")?,
                )?;
            }
            while r < d {
                r += 1;
                emit(
                    "add",
                    None,
                    Some(r),
                    after.next().ok_or("Missing addition")?,
                )?;
            }
            trailing = b + context;
        }
        for row in before.take((trailing - l) as usize) {
            l += 1;
            r += 1;
            emit("context", Some(l), Some(r), row)?;
        }
        data["items"] = json!(items);
        data["total"] = json!(total);
        data["page"] = json!(page);
        data["nextPage"] = json!((total > page * LINES).then_some(page + 1));
        Ok(())
    }
}
