import { copyText } from "./file-display.js";
import { renderCode, renderMarkdown } from "./preview.js";

const text = document.getElementById("sh-raw-buf").value;
const copy = document.getElementById("sh-vcopy");
copy.addEventListener("click", () => copyText(text, copy));

const article = document.getElementById("sh-md");
if (article) {
  renderMarkdown(article, text);
} else {
  const pre = document.getElementById("sh-code");
  if (window.hljs?.getLanguage(pre.dataset.language)) {
    renderCode(pre, text, pre.dataset.language);
  }
}
