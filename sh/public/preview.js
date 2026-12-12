export function renderMarkdown(container, text) {
  if (!window.marked || !window.DOMPurify) {
    container.textContent = text;
    return;
  }
  var html = window.marked.parse(text);
  container.innerHTML = window.DOMPurify.sanitize(html, {
    ADD_TAGS: ["video", "source"],
    ADD_ATTR: ["controls", "src", "type", "muted", "loop", "playsinline"]
  });
  if (window.hljs) {
    container.querySelectorAll("pre code").forEach(function (el) {
      window.hljs.highlightElement(el);
    });
  }
}

export function renderCode(pre, text, lang) {
  pre.replaceChildren();
  if (lang && lang !== "txt" && window.hljs && window.hljs.getLanguage(lang)) {
    var res = window.hljs.highlight(text, { language: lang });
    pre.innerHTML = res.value.split("\n").map(function (line, i) {
      return '<div class="sh-line"><span class="sh-ln">' + (i + 1) + '</span><span class="sh-lc">' + line + '</span></div>';
    }).join("");
  } else {
    text.split("\n").forEach(function (line, i) {
      var row = document.createElement("div");
      row.className = "sh-line";
      var ln = document.createElement("span");
      ln.className = "sh-ln";
      ln.textContent = String(i + 1);
      var lc = document.createElement("span");
      lc.className = "sh-lc";
      lc.textContent = line;
      row.appendChild(ln);
      row.appendChild(lc);
      pre.appendChild(row);
    });
  }
}
