import { addTextPreview, formatBytes, shortName, uploadLimitError } from "./file-display.js";

export function initFilePicker(onChange, onDrop, statusEl) {
  var drop = document.getElementById("sh-drop");
  var dropLabel = document.getElementById("sh-drop-label");
  var dropList = document.getElementById("sh-drop-list");
  var dropClearBtn = document.getElementById("sh-drop-clear");
  var fileInput = document.getElementById("sh-file");
  var selectedFiles = [];

  function addPreview(parent, file, collapsed) {
    var kind = file.type.split("/")[0];
    if (kind === "text" || /\.(txt|md|json|csv|log|js|ts|css|html|xml|py|rs|c|cpp|h|sh|toml|yaml|yml)$/i.test(file.name)) {
      addTextPreview(parent, file, !collapsed);
      return;
    }
    if (!["image", "audio", "video"].includes(kind)) return;

    var media = document.createElement(kind === "image" ? "img" : kind);
    media.className = "sh-drop-preview";
    if (kind === "image") {
      media.alt = file.name;
      media.loading = "lazy";
    } else {
      media.controls = true;
      media.preload = "metadata";
      media.setAttribute("aria-label", file.name);
    }

    if (collapsed && kind !== "image") {
      var details = document.createElement("details");
      var summary = document.createElement("summary");
      summary.textContent = "preview";
      details.append(summary, media);
      details.addEventListener("toggle", function () {
        if (details.open && details.isConnected && !media.src) {
          media.src = URL.createObjectURL(file);
        } else if (!details.open && kind !== "image") {
          media.pause();
        }
      });
      parent.append(details);
    } else {
      media.src = URL.createObjectURL(file);
      parent.append(media);
    }
  }

  function renderDropFiles() {
    dropList.querySelectorAll(".sh-drop-preview").forEach(function (media) {
      if (media instanceof HTMLMediaElement) media.pause();
      if (media.src) URL.revokeObjectURL(media.src);
    });
    dropList.replaceChildren();
    dropList.hidden = selectedFiles.length === 0;
    dropClearBtn.hidden = selectedFiles.length < 2;
    var total = selectedFiles.reduce((sum, item) => sum + item.size, 0);
    dropLabel.textContent = selectedFiles.length > 1
      ? selectedFiles.length + " files (" + formatBytes(total) + ")"
      : "drop files here or ctrl+v";

    selectedFiles.forEach(function (item, idx) {
      var li = document.createElement("li");
      var name = document.createElement("span");
      name.textContent = shortName(item.name, 40);
      if (item.name !== name.textContent) name.title = item.name;
      var rm = document.createElement("button");
      rm.type = "button";
      rm.textContent = "delete";
      rm.setAttribute("aria-label", "delete " + item.name);
      rm.addEventListener("click", function () {
        selectedFiles.splice(idx, 1);
        statusEl.textContent = "";
        renderDropFiles();
      });
      li.append(name, " (" + formatBytes(item.size) + ") ", rm);
      addPreview(li, item, selectedFiles.length > 4);
      dropList.appendChild(li);
    });
    onChange();
  }

  function addFiles(files) {
    var next = selectedFiles.concat(Array.from(files));
    var error = uploadLimitError(next);
    statusEl.textContent = error;
    if (error) return;
    selectedFiles = next;
    renderDropFiles();
  }

  function clear() {
    selectedFiles = [];
    renderDropFiles();
  }

  fileInput.addEventListener("change", function () {
    addFiles(fileInput.files);
    fileInput.value = "";
  });

  dropClearBtn.addEventListener("click", function () {
    clear();
    statusEl.textContent = "";
  });

  ["dragenter", "dragover"].forEach(function (ev) {
    drop.addEventListener(ev, function (e) {
      e.preventDefault();
      drop.classList.add("drag");
    });
  });
  ["dragleave", "drop"].forEach(function (ev) {
    drop.addEventListener(ev, function (e) {
      e.preventDefault();
      drop.classList.remove("drag");
    });
  });
  drop.addEventListener("drop", function (e) {
    if (e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files.length > 0) {
      onDrop();
      addFiles(e.dataTransfer.files);
    }
  });
  document.getElementById("sh-browse").addEventListener("click", function () {
    fileInput.click();
  });

  return { addFiles, clear, get files() { return selectedFiles; } };
}
