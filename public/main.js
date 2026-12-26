(function () {
  fetch("/api/views", { method: "POST" }).then(function (r) {
    if (!r.ok) throw new Error(r.status);
    return r.json();
  }).then(function (j) {
    document.getElementById("views").textContent = j.views;
    document.getElementById("views-line").hidden = false;
  }).catch(function () {});
})();

(function () {
  var d = new Date(document.lastModified);
  if (isNaN(d)) return;
  function p(n) { return n < 10 ? "0" + n : "" + n; }
  document.getElementById("updated").textContent =
    d.getFullYear() + "-" + p(d.getMonth() + 1) + "-" + p(d.getDate());
})();
