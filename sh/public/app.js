import { refreshSpace } from "./space.js";
import { renderCode, renderMarkdown } from "./preview.js";
import { addTextPreview, copyText, formatBytes, fullUrl, shortName, uploadLimitError } from "./file-display.js";
import { initAuth } from "./auth.js";
import { initFileList } from "./file-list.js";
import { initFilePicker } from "./file-picker.js";
import { buildPasteItem, detectExtension } from "./paste.js";

var form = document.getElementById("sh-form");
var tabs = document.querySelectorAll("[data-tab]");
var panels = document.querySelectorAll("[data-panel]");
var titleBox = document.getElementById("sh-title-box");
var titleInput = document.getElementById("sh-title");
var bundleTitleBox = document.getElementById("sh-bundle-title-box");
var bundleTitleInput = document.getElementById("sh-bundle-title");
var mdToggle = document.getElementById("sh-md-toggle");
var previewToggle = document.getElementById("sh-preview-toggle");
var addTextBtn = document.getElementById("sh-add-text");
var textQueueEl = document.getElementById("sh-text-queue");
var addMediaBtn = document.getElementById("sh-add-media");
var mediaInput = document.getElementById("sh-media");
var mediaQueue = document.getElementById("sh-media-queue");
var mediaInfo = document.getElementById("sh-media-info");
var mediaExpire = document.getElementById("sh-media-expire");
var mediaInsert = document.getElementById("sh-media-insert");
var mediaCancel = document.getElementById("sh-media-cancel");
var textInput = document.getElementById("sh-text");
var previewEl = document.getElementById("sh-preview");
var expireInput = document.getElementById("sh-expire");
var expireNever = document.getElementById("sh-expire-never");
var passwordInput = document.getElementById("sh-password");
var oneshotInput = document.getElementById("sh-oneshot");
var submitBtn = document.getElementById("sh-submit");
var clearBtn = document.getElementById("sh-clear");
var statusEl = document.getElementById("sh-status");
var resultBox = document.getElementById("sh-result");
var resultLink = document.getElementById("sh-result-link");
var copyBtn = document.getElementById("sh-copy");
var mode = "file";
var queuedTexts = [];
var editingId = null;
var pendingMedia = [];
var isMarkdown = false;
var isPreview = false;

const picker = initFilePicker(updateTitleVisibility, () => setMode("file"), statusEl);
const loadFiles = initFileList({ statusEl, resultBox, resultLink, editPaste });
initAuth(loadFiles, () => {
  resultBox.hidden = true;
  statusEl.textContent = "";
});

function editPaste(file, content) {
  editingId = file.id;
  setMode("paste");
  setPreview(false);
  titleInput.value = file.orig_name && file.orig_name !== file.id && !/^paste\.[a-z0-9]+$/i.test(file.orig_name) ? file.orig_name : "";
  textInput.value = content;
  setMarkdown(file.mime === "text/markdown");
  updatePasteSize();
  statusEl.textContent = "editing " + file.id;
  textInput.focus();
}

function updatePasteSize() {
  if (mode !== "paste") return;
  textInput.style.height = "auto";
  var top = textInput.getBoundingClientRect().top;
  var maxH = Math.max(180, window.innerHeight - top - 140);
  textInput.style.height = Math.min(textInput.scrollHeight + 2, maxH) + "px";
}

function updateTitleVisibility() {
  titleBox.hidden = mode === "file" && picker.files.length === 0;
}

function setMode(next) {
  if (next !== "file") {
    document.querySelectorAll('[data-panel="file"] :is(audio, video)').forEach(function (media) {
      media.pause();
    });
  }
  mode = next;
  tabs.forEach(function (t) {
    var active = t.getAttribute("data-tab") === mode;
    t.disabled = active;
    t.setAttribute("aria-selected", active ? "true" : "false");
  });
  panels.forEach(function (p) {
    p.hidden = p.getAttribute("data-panel") !== mode;
  });
  updatePasteSize();
  updateTitleVisibility();
  var allowNever = mode === "paste";
  expireNever.hidden = !allowNever;
  expireNever.disabled = !allowNever;
  if (!allowNever && expireInput.value === "never") {
    expireInput.value = "600";
  }
  submitBtn.textContent = editingId ? "save" : "upload";
  clearBtn.hidden = !editingId;
  addTextBtn.hidden = !!editingId;
  statusEl.textContent = "";
}

tabs.forEach(function (t) {
  t.addEventListener("click", function () {
    setMode(t.getAttribute("data-tab"));
  });
});

function resetForm() {
  editingId = null;
  picker.clear();
  queuedTexts = [];
  renderTextQueue();
  titleInput.value = "";
  bundleTitleInput.value = "";
  textInput.value = "";
  if (passwordInput) passwordInput.value = "";
  oneshotInput.checked = false;
  setPreview(false);
  setMarkdown(false);
  clearMediaQueue();
  submitBtn.textContent = "upload";
  clearBtn.hidden = true;
  addTextBtn.hidden = false;
  updatePasteSize();
  updateTitleVisibility();
}

clearBtn.addEventListener("click", function () {
  if (editingId) {
    resetForm();
  } else {
    picker.clear();
  }
  statusEl.textContent = "";
});

function insertAtCursor(snippet) {
  var start = textInput.selectionStart || 0;
  var end = textInput.selectionEnd || 0;
  var val = textInput.value;
  var prefix = start > 0 && val[start - 1] !== "\n" ? "\n" : "";
  var suffix = end < val.length && val[end] !== "\n" ? "\n" : "";
  var text = prefix + snippet + suffix;
  textInput.value = val.slice(0, start) + text + val.slice(end);
  textInput.selectionStart = textInput.selectionEnd = start + text.length;
  textInput.focus();
  updatePasteSize();
  updateTitleVisibility();
}

var clearTexts = document.getElementById("sh-text-clear");
clearTexts.addEventListener("click", function () {
  queuedTexts = [];
  bundleTitleInput.value = "";
  renderTextQueue();
  statusEl.textContent = "";
});

function renderTextQueue() {
  clearTexts.hidden = queuedTexts.length < 2;
  textQueueEl.textContent = "";
  textQueueEl.hidden = queuedTexts.length === 0;
  bundleTitleBox.hidden = queuedTexts.length === 0;
  queuedTexts.forEach(function (item, idx) {
    var li = document.createElement("li");
    var label = item.title || ("paste-" + (idx + 1) + "." + item.ext);
    var nameSpan = document.createElement("span");
    nameSpan.textContent = shortName(label, 40);
    if (label !== nameSpan.textContent) nameSpan.title = label;
    li.appendChild(nameSpan);

    var sz = document.createElement("span");
    sz.textContent = formatBytes(item.blob.size);
    li.append(" ", sz, " ");

    var rm = document.createElement("button");
    rm.type = "button";
    rm.textContent = "delete";
    rm.addEventListener("click", function () {
      queuedTexts.splice(idx, 1);
      renderTextQueue();
    });
    li.appendChild(rm);
    addTextPreview(li, item.blob, false);
    textQueueEl.appendChild(li);
  });
}

addTextBtn.addEventListener("click", function () {
  if (!textInput.value) {
    statusEl.textContent = "paste something first";
    textInput.focus();
    return;
  }
  statusEl.textContent = "";
  var item = buildPasteItem(textInput.value, titleInput.value, isMarkdown);
  var error = uploadLimitError(queuedTexts.concat(item).map(entry => entry.blob));
  if (error) {
    statusEl.textContent = error;
    return;
  }
  queuedTexts.push(item);
  textInput.value = "";
  titleInput.value = "";
  if (isPreview) setPreview(false);
  setMarkdown(false);
  updatePasteSize();
  renderTextQueue();
  textInput.focus();
});

textInput.addEventListener("input", updatePasteSize);
window.addEventListener("resize", updatePasteSize);

function setMarkdown(next) {
  isMarkdown = next;
  addMediaBtn.hidden = !isMarkdown;
  mdToggle.textContent = "markdown: " + (isMarkdown ? "on" : "off");
  mdToggle.setAttribute("aria-pressed", isMarkdown ? "true" : "false");
  if (isPreview) setPreview(true);
}

function setPreview(next) {
  isPreview = next;
  previewToggle.textContent = isPreview ? "edit" : "preview";
  textInput.hidden = isPreview;
  previewEl.hidden = !isPreview;
  if (!isPreview) return;
  if (isMarkdown) {
    renderMarkdown(previewEl, textInput.value);
  } else {
    const pre = document.createElement("pre");
    const extension = titleInput.value.trim().match(/\.([a-z0-9]{1,12})$/i);
    renderCode(pre, textInput.value, extension?.[1].toLowerCase());
    previewEl.replaceChildren(pre);
  }
}

mdToggle.addEventListener("click", function () {
  setMarkdown(!isMarkdown);
});
previewToggle.addEventListener("click", function () {
  setPreview(!isPreview);
});

function queueMedia(fileList) {
  var files = Array.prototype.slice.call(fileList || []);
  if (files.length === 0) return;
  var error = files.map(file => uploadLimitError([file])).find(Boolean);
  if (error) {
    statusEl.textContent = error;
    return;
  }
  pendingMedia = pendingMedia.concat(files);
  if (!isMarkdown) setMarkdown(true);
  if (isPreview) setPreview(false);
  var total = 0;
  pendingMedia.forEach(function (f) { total += f.size || 0; });
  mediaInfo.textContent = pendingMedia.length === 1
    ? (pendingMedia[0].name || "media") + " (" + formatBytes(total) + ")"
    : pendingMedia.length + " files (" + formatBytes(total) + ")";
  mediaQueue.hidden = false;
  mediaInput.value = "";
}

function clearMediaQueue() {
  pendingMedia = [];
  mediaQueue.hidden = true;
  mediaInfo.textContent = "";
  mediaInput.value = "";
}

function uploadQueuedMedia() {
  if (pendingMedia.length === 0) return;
  var files = pendingMedia.slice();
  var exp = mediaExpire.value;
  mediaInsert.disabled = true;
  mediaCancel.disabled = true;

  var chain = Promise.resolve();
  files.forEach(function (f) {
    chain = chain.then(function () {
      statusEl.textContent = "uploading " + (f.name || "media") + "...";
      var fd = new FormData();
      fd.append("file", f, f.name || "pasted.png");
      if (exp) fd.append("expire", exp);
      return fetch("/api/upload", {
        method: "POST",
        body: fd,
        credentials: "same-origin"
      }).then(function (r) {
        if (!r.ok) throw new Error("upload error " + r.status);
        return r.json();
      }).then(function (res) {
        var url = fullUrl(res);
        if (/^video\//i.test(res.mime || f.type || "")) {
          insertAtCursor('<video src="' + url + '" controls></video>');
        } else {
          insertAtCursor("![" + (res.orig_name || "image") + "](" + url + ")");
        }
      });
    });
  });

  chain.then(function () {
    mediaInsert.disabled = false;
    mediaCancel.disabled = false;
    clearMediaQueue();
    statusEl.textContent = "inserted";
    refreshSpace();
    loadFiles();
  }).catch(function (err) {
    mediaInsert.disabled = false;
    mediaCancel.disabled = false;
    statusEl.textContent = err.message || "upload failed";
  });
}

mediaInsert.addEventListener("click", uploadQueuedMedia);
mediaCancel.addEventListener("click", clearMediaQueue);

addMediaBtn.addEventListener("click", function () {
  mediaInput.click();
});

mediaInput.addEventListener("change", function () {
  queueMedia(mediaInput.files);
});

["dragenter", "dragover"].forEach(function (ev) {
  textInput.addEventListener(ev, function (e) {
    e.preventDefault();
  });
});
textInput.addEventListener("drop", function (e) {
  if (e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files.length > 0) {
    e.preventDefault();
    queueMedia(e.dataTransfer.files);
  }
});

document.addEventListener("paste", function (e) {
  if (!e.clipboardData) return;
  var files = e.clipboardData.files;
  if (files && files.length > 0) {
    e.preventDefault();
    if (mode === "paste") {
      queueMedia(files);
    } else {
      setMode("file");
      picker.addFiles(files);
    }
    return;
  }
  var active = document.activeElement;
  if (active && (active.tagName === "TEXTAREA" || active.tagName === "INPUT")) return;
  var text = e.clipboardData.getData("text/plain");
  if (text) {
    e.preventDefault();
    setMode("paste");
    textInput.value = text;
    textInput.focus();
  }
});

textInput.addEventListener("keydown", function (e) {
  if (e.key === "Tab") {
    e.preventDefault();
    var start = textInput.selectionStart;
    var end = textInput.selectionEnd;
    textInput.value = textInput.value.slice(0, start) + "  " + textInput.value.slice(end);
    textInput.selectionStart = textInput.selectionEnd = start + 2;
  } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
    e.preventDefault();
    form.requestSubmit();
  }
});

copyBtn.addEventListener("click", function () {
  copyText(resultLink.href, copyBtn);
});

form.addEventListener("submit", function (e) {
  e.preventDefault();
  if (editingId && mode === "paste") {
    if (!textInput.value) {
      statusEl.textContent = "paste something first";
      return;
    }
    var titleVal = titleInput.value.trim();
    var hasExt = /\.[a-zA-Z0-9]{1,12}$/.test(titleVal);
    if (titleVal && !hasExt) {
      var det = detectExtension(textInput.value, isMarkdown, "");
      if (det) titleVal = titleVal + "." + det;
    }
    submitBtn.disabled = true;
    statusEl.textContent = "saving...";
    fetch("/api/files/" + encodeURIComponent(editingId), {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        content: textInput.value,
        title: titleVal,
        markdown: isMarkdown
      })
    }).then(function (r) {
      if (!r.ok) throw new Error("error " + r.status);
      return r.json();
    }).then(function (res) {
      submitBtn.disabled = false;
      var url = fullUrl(res);
      statusEl.textContent = "saved";
      resultLink.href = url;
      resultLink.textContent = url;
      resultBox.hidden = false;
      resetForm();
      refreshSpace();
      loadFiles();
    }).catch(function (err) {
      submitBtn.disabled = false;
      statusEl.textContent = err.message || "save failed";
    });
    return;
  }

  var fd = new FormData();

  if (mode === "file") {
    if (picker.files.length === 0) {
      statusEl.textContent = "select a file first";
      return;
    }
    picker.files.forEach(function (f) {
      fd.append("file", f);
    });
    var fileTitle = titleInput.value.trim();
    if (fileTitle) {
      if (picker.files.length === 1) {
        var fExtMatch = (picker.files[0].name || "").match(/(\.[a-zA-Z0-9]{1,12})$/);
        if (fExtMatch && !/\.[a-zA-Z0-9]{1,12}$/.test(fileTitle)) {
          fileTitle += fExtMatch[1];
        }
      }
      fd.append("title", fileTitle);
    }
  } else {
    var pasteItems = queuedTexts.slice();
    if (textInput.value) {
      pasteItems.push(buildPasteItem(textInput.value, titleInput.value, isMarkdown));
    }
    if (pasteItems.length === 0) {
      statusEl.textContent = "paste something first";
      return;
    }
    if (pasteItems.length === 1) {
      var single = pasteItems[0];
      fd.append("file", single.blob, single.fname);
      var singleTitle = single.title || bundleTitleInput.value.trim();
      if (singleTitle) fd.append("title", singleTitle);
    } else {
      pasteItems.forEach(function (item, idx) {
        var itemName = item.title || ("paste-" + (idx + 1) + "." + item.ext);
        fd.append("file", item.blob, itemName);
      });
      var bundleTitle = bundleTitleInput.value.trim();
      if (bundleTitle) fd.append("title", bundleTitle);
    }
  }

  var error = uploadLimitError(fd.getAll("file"));
  if (error) {
    statusEl.textContent = error;
    return;
  }
  if (expireInput.value) fd.append("expire", expireInput.value);
  if (passwordInput && passwordInput.value) fd.append("password", passwordInput.value);
  if (oneshotInput.checked) fd.append("oneshot", "1");

  submitBtn.disabled = true;
  resultBox.hidden = true;
  statusEl.textContent = "uploading...";

  var xhr = new XMLHttpRequest();
  xhr.open("POST", "/api/upload");
  xhr.withCredentials = true;

  xhr.upload.addEventListener("progress", function (ev) {
    if (ev.lengthComputable && ev.total > 0) {
      var pct = Math.round((ev.loaded / ev.total) * 100);
      statusEl.textContent = "uploading... " + pct + "%";
    }
  });

  xhr.addEventListener("load", function () {
    submitBtn.disabled = false;
    if (xhr.status >= 200 && xhr.status < 300) {
      var res = JSON.parse(xhr.responseText);
      var url = fullUrl(res);
      statusEl.textContent = "done";
      resultLink.href = url;
      resultLink.textContent = url;
      resultBox.hidden = false;
      resetForm();
      refreshSpace();
      loadFiles();
    } else {
      var errors = {
        408: "upload timed out",
        413: "upload too large",
        429: "upload limit reached, try again later",
        507: "not enough free space on the server"
      };
      statusEl.textContent = errors[xhr.status] || "error " + xhr.status;
    }
  });

  xhr.addEventListener("error", function () {
    submitBtn.disabled = false;
    statusEl.textContent = "network error";
  });

  xhr.send(fd);
});

var updatedEl = document.getElementById("updated");
if (updatedEl) {
  var modDate = new Date(document.lastModified);
  if (!isNaN(modDate)) {
    var pad2 = function (n) { return n < 10 ? "0" + n : "" + n; };
    updatedEl.textContent =
      modDate.getFullYear() + "-" + pad2(modDate.getMonth() + 1) + "-" + pad2(modDate.getDate());
  }
}
