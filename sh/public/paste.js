var PASTE_EXT_MAP = {
  rust: "rs", python: "py", javascript: "js", typescript: "ts",
  markdown: "md", bash: "sh", shell: "sh", yaml: "yml",
  csharp: "cs", fsharp: "fs", ruby: "rb", perl: "pl",
  kotlin: "kt", objectivec: "m", plaintext: "txt"
};

export function detectExtension(content, markdown, fallback) {
  if (markdown) return "md";
  if (window.hljs && content.trim()) {
    var match = window.hljs.highlightAuto(content);
    if (match && match.language && match.relevance > 2) {
      return PASTE_EXT_MAP[match.language] || match.language;
    }
  }
  return fallback;
}

export function buildPasteItem(content, rawTitle, md) {
  var title = (rawTitle || "").trim();
  var hasExt = /\.[a-zA-Z0-9]{1,12}$/.test(title);
  var detectedExt = hasExt ? (md ? "md" : "txt") : detectExtension(content, md, "txt");
  if (title && !hasExt) title += "." + detectedExt;
  var mime = md ? "text/markdown;charset=utf-8" : "text/plain;charset=utf-8";
  var blob = new Blob([content], { type: mime });
  return {
    blob: blob,
    title: title,
    ext: detectedExt,
    fname: title || ("paste." + detectedExt)
  };
}
