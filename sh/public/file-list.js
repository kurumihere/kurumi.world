import { copyText, filePath, formatBytes, fullUrl, shortName } from "./file-display.js";

export function initFileList({ statusEl, resultBox, resultLink, editPaste }) {
  var filesWrap = document.getElementById("sh-files-wrap");
  var filesList = document.getElementById("sh-files");
  var metaEl = document.getElementById("sh-meta");
  var refreshBtn = document.getElementById("sh-refresh");

  function renderFiles(files) {
    filesList.textContent = "";
    filesWrap.hidden = files.length === 0;
    if (files.length === 0) {
      metaEl.textContent = "";
      return;
    }

    var total = 0;
    files.forEach(function (f) { total += f.size || 0; });
    metaEl.textContent = "(" + files.length + ", " + formatBytes(total) + ")";

    files.forEach(function (f) {
      var li = document.createElement("li");
      var url = fullUrl(f);

      var a = document.createElement("a");
      a.href = filePath(f);
      a.target = "_blank";
      a.rel = "noopener";
      var fullName = f.orig_name && !/^paste\.[a-z0-9]+$/i.test(f.orig_name) ? f.orig_name : f.id;
      a.textContent = shortName(fullName, 24);
      if (fullName !== a.textContent) a.title = fullName;
      li.appendChild(a);

      var parts = [formatBytes(f.size || 0)];
      if (f.protected) parts.push("locked");
      if (f.oneshot) parts.push("burn");
      if (f.expires_at) {
        var d = new Date(f.expires_at);
        var pad = function (n) { return n < 10 ? "0" + n : "" + n; };
        parts.push("exp " + d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate()) + " " + pad(d.getHours()) + ":" + pad(d.getMinutes()));
      }
      var meta = document.createElement("span");
      meta.className = "sh-meta";
      meta.textContent = " (" + parts.join(", ") + ")";
      li.appendChild(meta);

      li.appendChild(document.createTextNode(" "));
      var cbtn = document.createElement("button");
      cbtn.type = "button";
      cbtn.className = "gb-btn";
      cbtn.textContent = "[copy]";
      cbtn.addEventListener("click", function () { copyText(url, cbtn); });
      li.appendChild(cbtn);

      li.appendChild(document.createTextNode(" "));
      if (!f.oneshot && /^text\/|application\/(json|javascript|xml|toml)/i.test(f.mime || "")) {
        li.appendChild(document.createTextNode(" "));
        var ebtn = document.createElement("button");
        ebtn.type = "button";
        ebtn.className = "gb-btn";
        ebtn.textContent = "[edit]";
        ebtn.addEventListener("click", function () {
          ebtn.disabled = true;
          fetch("/" + encodeURIComponent(f.id) + "?raw=1", { credentials: "same-origin" })
            .then(function (r) {
              if (!r.ok) throw new Error("error " + r.status);
              return r.text();
            })
            .then(function (txt) {
              ebtn.disabled = false;
              editPaste(f, txt);
            })
            .catch(function (err) {
              ebtn.disabled = false;
              statusEl.textContent = err.message || "failed";
            });
        });
        li.appendChild(ebtn);
      }

      li.appendChild(document.createTextNode(" "));
      var pbtn = document.createElement("button");
      pbtn.type = "button";
      pbtn.className = "gb-btn";
      pbtn.textContent = "[pass]";
      pbtn.addEventListener("click", function () {
        var existing = li.querySelector(".sh-pass-edit");
        if (existing) {
          existing.remove();
          return;
        }
        var wrap = document.createElement("div");
        wrap.className = "sh-pass-edit";
        wrap.style.marginTop = "4px";
        wrap.style.textIndent = "0";
        var inp = document.createElement("input");
        inp.type = "password";
        inp.className = "sh-opt-input";
        inp.placeholder = f.protected ? "new or empty" : "set password";
        inp.setAttribute("aria-label", "new password");
        var sbtn = document.createElement("button");
        sbtn.type = "button";
        sbtn.className = "gb-btn";
        sbtn.textContent = "[save]";
        sbtn.style.marginLeft = "6px";
        var savePass = function () {
          sbtn.disabled = true;
          fetch("/api/files/" + encodeURIComponent(f.id), {
            method: "PATCH",
            credentials: "same-origin",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ password: inp.value })
          }).then(function (r) {
            if (!r.ok) throw new Error("error " + r.status);
            statusEl.textContent = inp.value ? "password updated" : "password removed";
            loadFiles();
          }).catch(function (err) {
            sbtn.disabled = false;
            statusEl.textContent = err.message || "failed";
          });
        };
        sbtn.addEventListener("click", savePass);
        inp.addEventListener("keydown", function (e) {
          if (e.key === "Enter") { e.preventDefault(); savePass(); }
          if (e.key === "Escape") wrap.remove();
        });
        wrap.appendChild(inp);
        wrap.appendChild(sbtn);
        li.appendChild(wrap);
        inp.focus();
      });
      li.appendChild(pbtn);

      li.appendChild(document.createTextNode(" "));
      var dbtn = document.createElement("button");
      dbtn.type = "button";
      dbtn.className = "gb-btn";
      dbtn.textContent = "[del]";
      dbtn.addEventListener("click", function () {
        dbtn.disabled = true;
        fetch("/api/files/" + encodeURIComponent(f.id), {
          method: "DELETE",
          credentials: "same-origin"
        }).then(function (r) {
          if (r.ok || r.status === 404) {
            if (!resultBox.hidden && resultLink.href === url) {
              resultBox.hidden = true;
              statusEl.textContent = "";
            }
            loadFiles();
          } else {
            dbtn.disabled = false;
            statusEl.textContent = "delete failed (" + r.status + ")";
          }
        }).catch(function () {
          dbtn.disabled = false;
        });
      });
      li.appendChild(dbtn);

      filesList.appendChild(li);
    });
  }

  function loadFiles() {
    fetch("/api/files", { credentials: "same-origin" })
      .then(function (r) {
        if (!r.ok) throw new Error("failed (" + r.status + ")");
        return r.json();
      })
      .then(renderFiles)
      .catch(function (err) {
        statusEl.textContent = err.message || "error";
      });
  }

  refreshBtn.addEventListener("click", loadFiles);
  return loadFiles;
}
