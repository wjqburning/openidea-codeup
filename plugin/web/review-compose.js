"use strict";

// Unsent text belongs to this tab and this comparison only.
const reviewNotes = new Map();
function closeComposer() {
  $("review-compose")?.remove();
}

function composeReview({key, path, target, preview, reply, send}) {
  if (busy || savedNeedsRefresh) return;
  closeComposer();
  const at = revision;
  const form = node("form", "review-compose");
  form.id = "review-compose";
  const heading = node("div", "compose-heading");
  const context = node("strong", "ellipsis", reply ? reviewLabel("reply") : path);
  context.title = context.textContent;
  heading.append(context);
  const input = textField(t("commentHint"));
  input.maxLength = 65535;
  const editor = markdownField(input, t("emptyComment"), "review-note");
  const status = node("span", "error");
  status.setAttribute("role", "alert");
  const actions = node("div", "actions");
  const cancel = button(t("cancel"), () => {
    reviewNotes.delete(identity);
    form.remove();
  });
  const publish = node("button", "primary", reply ? reviewLabel("reply") : t("publish"));
  const draft = node("button", "", t("saveDraft"));
  actions.append(cancel);
  if (!reply) actions.append(draft);
  actions.append(publish);
  form.append(heading, editor, status, actions);
  $("changes").append(form);
  const identity = JSON.stringify([current.left, current.right, key, reply ? "reply" : target || "manual"]);
  const note = reviewNotes.get(identity);
  input.value = note?.text || "";
  let number;
  function remember() {
    if (input.value) reviewNotes.set(identity, {text:input.value, number:number?.value});
    else reviewNotes.delete(identity);
  }
  function update() {
    publish.disabled = draft.disabled = !input.value.trim() || (!reply && !target);
    remember();
  }
  input.oninput = update;
  function select(side, line) {
    target = {rowKey:key, comparisonKey:key, side, line};
    update();
  }
  if (preview) {
    number = node("input");
    number.type = "number";
    number.min = 1;
    number.max = 4294967295;
    number.placeholder = reviewLabel("number");
    number.setAttribute("aria-label", reviewLabel("number"));
    number.value = note?.number || "1";
    const choices = node("div", "line-options");
    heading.append(number, choices);
    let sequence = 0;
    async function inspect() {
      const ticket = ++sequence;
      const n = number.valueAsNumber;
      target = undefined;
      choices.replaceChildren();
      status.textContent = "";
      update();
      if (!number.validity.valid || !n) return;
      try {
        const lines = n === 1 ? preview : await send({kind:"lineOptions",key,number:n});
        if (ticket !== sequence || !form.isConnected || at !== revision) return;
        for (const side of ["left", "right"]) {
          if (lines[side] == null) continue;
          const option = button("", () => {
            for (const el of choices.children) el.setAttribute("aria-pressed", String(el === option));
            select(side, n-1);
          }, "ellipsis");
          option.title = reviewLabel(side) + " · " + n + "  " + lines[side];
          option.textContent = option.title;
          option.setAttribute("aria-pressed","false");
          choices.append(option);
        }
        if (!choices.childElementCount) status.textContent = reviewLabel("missingLine");
      } catch (e) {
        if (ticket === sequence) status.textContent = e.message;
      }
    }
    number.oninput = inspect;
    void inspect();
    number.focus();
    number.select();
  } else {
    if (target) heading.append(node("span", "muted", reviewLabel(target.side) + " · " + (target.line + 1)));
    input.focus();
    update();
  }
  form.onkeydown = e => {
    if (e.isComposing || form.inert) return;
    if (e.key === "Escape") cancel.click();
    if (e.key === "Enter" && e.target === number) {
      e.preventDefault();
      form.querySelector(".line-options button")?.focus();
      return;
    }
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !publish.disabled) {
      e.preventDefault();
      publish.click();
    }
  };
  form.onsubmit = event => {
    event.preventDefault();
    if (form.inert || busy || publish.disabled || at !== revision || !form.isConnected) return;
    const publication = event.submitter === draft ? "draft" : "publish";
    const content = input.value;
    void run(async () => {
      form.inert = true;
      status.textContent = "";
      try {
        await send(reply ? {kind:"reply",key,content} : {kind:"line",target,publication,content});
        if (!reply && publication === "draft") refreshDrafts();
        reviewNotes.delete(identity);
        form.remove();
      } catch (e) {
        if (!form.isConnected) throw e;
        status.textContent = e.message;
      } finally { form.inert = false; }
    });
  };
}
