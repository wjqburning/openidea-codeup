use super::*;
impl Editor {
    pub(super) fn present_checks(&mut self, mut report: Value) -> Value {
        self.check_links.clear();
        if let Some(tasks) = report["tasks"].as_array_mut() {
            for task in tasks {
                if let Some(link) = task["link"]
                    .take()
                    .as_str()
                    .filter(|url| valid_check_link(url))
                {
                    task["link"] = json!(self.check_links.len());
                    self.check_links.push(link.to_owned());
                }
            }
        }

        report
    }
}
