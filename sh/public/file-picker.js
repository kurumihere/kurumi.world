import { formatBytes, shortName } from "./file-display.js";

export function initFilePicker(onChange, onDrop, statusEl) {
  var drop = document.getElementById("sh-drop");
  var dropLabel = document.getElementById("sh-drop-label");
  var dropList = document.getElementById("sh-drop-list");
  var dropClearBtn = document.getElementById("sh-drop-clear");
  var dropUrl = null;
  var fileInput = document.getElementById("sh-file");
  var selectedFiles = [];

  function renderDropFiles() {
    if (dropUrl) {
      URL.revokeObjectURL(dropUrl);
      dropUrl = null;
    }
    var oldPrev = drop.querySelector(".sh-drop-preview");
    if (oldPrev) oldPrev.remove();
    dropList.textContent = "";

    if (selectedFiles.length === 0) {
      drop.classList.remove("has-file");
      dropLabel.textContent = "drop files here, click to browse, or ctrl+v";
      dropList.hidden = true;
      dropClearBtn.hidden = true;
      fileInput.value = "";
    } else if (selectedFiles.length === 1) {
      var f = selectedFiles[0];
      drop.classList.add("has-file");
      dropList.hidden = true;
      dropClearBtn.hidden = false;
      if (/^image\//i.test(f.type)) {
        dropUrl = URL.createObjectURL(f);
        var img = document.createElement("img");
        img.className = "sh-drop-preview";
        img.src = dropUrl;
        img.alt = f.name;
        drop.insertBefore(img, dropLabel);
      } else if (/^video\//i.test(f.type)) {
        dropUrl = URL.createObjectURL(f);
        var vid = document.createElement("video");
        vid.className = "sh-drop-preview";
        vid.src = dropUrl;
        vid.controls = true;
        vid.muted = true;
        drop.insertBefore(vid, dropLabel);
      }
      dropLabel.textContent = f.name + " (" + formatBytes(f.size) + ")";
    } else {
      drop.classList.add("has-file");
      dropClearBtn.hidden = false;
      var total = 0;
      selectedFiles.forEach(function (item) { total += item.size || 0; });
      dropLabel.textContent = selectedFiles.length + " files (" + formatBytes(total) + ")";
      dropList.hidden = false;
      selectedFiles.forEach(function (item, idx) {
        var li = document.createElement("li");
        var nameSpan = document.createElement("span");
        nameSpan.textContent = shortName(item.name, 40);
        if (item.name !== nameSpan.textContent) nameSpan.title = item.name;
        li.appendChild(nameSpan);

        var sz = document.createElement("span");
        sz.className = "sh-meta";
        sz.textContent = formatBytes(item.size || 0);
        li.appendChild(sz);

        var rm = document.createElement("button");
        rm.type = "button";
        rm.className = "gb-btn";
        rm.textContent = "[x]";
        rm.title = "remove";
        rm.addEventListener("click", function () {
          selectedFiles.splice(idx, 1);
          renderDropFiles();
        });
        li.appendChild(rm);
        dropList.appendChild(li);
      });
    }
    onChange();
  }

  function setFiles(list) {
    if (!list || list.length === 0) {
      selectedFiles = [];
    } else {
      selectedFiles = Array.prototype.slice.call(list);
    }
    renderDropFiles();
  }

  fileInput.addEventListener("change", function () {
    if (fileInput.files && fileInput.files.length > 0) setFiles(fileInput.files);
  });

  dropClearBtn.addEventListener("click", function () {
    setFiles(null);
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
      setFiles(e.dataTransfer.files);
    }
  });
  drop.addEventListener("keydown", function (e) {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      fileInput.click();
    }
  });

  return { setFiles, get files() { return selectedFiles; } };
}
