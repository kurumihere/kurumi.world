export function formatBytes(n) {
  if (n < 1024) return n + " B";
  if (n < 1048576) return (n / 1024).toFixed(1) + " KB";
  if (n < 1073741824) return (n / 1048576).toFixed(1) + " MB";
  return (n / 1073741824).toFixed(2) + " GB";
}

export function copyText(text, btn) {
  if (!navigator.clipboard) return;
  navigator.clipboard.writeText(text).then(function () {
    var orig = btn.textContent;
    btn.textContent = "[copied]";
    setTimeout(function () { btn.textContent = orig; }, 1200);
  });
}

export function filePath(f) {
  var base = "/" + encodeURIComponent(f.id);
  if (f.files && f.files.length > 0) return base;
  if (f.orig_name && f.orig_name !== f.id && !/^paste\.[a-z0-9]+$/i.test(f.orig_name)) {
    return base + "/" + encodeURIComponent(f.orig_name);
  }
  return base;
}

export function fullUrl(f) {
  return location.origin + filePath(f);
}

export function shortName(name, max) {
  max = max || 24;
  if (!name || name.length <= max) return name;
  var dot = name.lastIndexOf(".");
  var ext = dot > 0 && name.length - dot <= 8 ? name.slice(dot) : "";
  var keep = Math.max(4, max - ext.length - 3);
  return name.slice(0, keep) + "..." + ext;
}
