export function initAuth(loadFiles, onLogout) {
  var userLabel = document.getElementById("sh-user-label");
  var authBtns = document.getElementById("sh-auth-btns");
  var showLoginBtn = document.getElementById("sh-show-login");
  var showRegBtn = document.getElementById("sh-show-reg");
  var logoutBtn = document.getElementById("sh-logout-btn");
  var authForm = document.getElementById("sh-auth-form");
  var authUser = document.getElementById("sh-auth-user");
  var authPass = document.getElementById("sh-auth-pass");
  var authSubmit = document.getElementById("sh-auth-submit");
  var authCancel = document.getElementById("sh-auth-cancel");
  var authStatus = document.getElementById("sh-auth-status");
  var authMode = "login";

  function renderMe(username) {
    if (username) {
      userLabel.textContent = username;
      authBtns.hidden = true;
      logoutBtn.hidden = false;
      authForm.hidden = true;
    } else {
      userLabel.textContent = "";
      authBtns.hidden = false;
      logoutBtn.hidden = true;
    }
  }

  function loadMe() {
    return fetch("/api/me", { credentials: "same-origin" })
      .then(function (r) { return r.ok ? r.json() : { username: null }; })
      .then(function (d) { renderMe(d.username || null); })
      .catch(function () {});
  }

  function openAuth(nextMode) {
    authMode = nextMode;
    authSubmit.textContent = nextMode === "register" ? "[register]" : "[login]";
    authStatus.textContent = "";
    authForm.hidden = false;
    authUser.focus();
  }

  showLoginBtn.addEventListener("click", function () { openAuth("login"); });
  showRegBtn.addEventListener("click", function () { openAuth("register"); });
  authCancel.addEventListener("click", function () {
    authForm.hidden = true;
    authStatus.textContent = "";
  });

  authForm.addEventListener("submit", function (e) {
    e.preventDefault();
    authSubmit.disabled = true;
    authStatus.textContent = "...";
    fetch("/api/" + authMode, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ username: authUser.value.trim(), password: authPass.value })
    }).then(function (r) {
      if (!r.ok) return r.text().then(function (t) { throw new Error(t || ("error " + r.status)); });
      return r.json();
    }).then(function (d) {
      authSubmit.disabled = false;
      authUser.value = "";
      authPass.value = "";
      renderMe(d.username);
      loadFiles();
    }).catch(function (err) {
      authSubmit.disabled = false;
      authStatus.textContent = err.message || "failed";
    });
  });

  logoutBtn.addEventListener("click", function () {
    fetch("/api/logout", { method: "POST", credentials: "same-origin" })
      .then(function (response) {
        if (!response.ok) throw new Error("logout failed (" + response.status + ")");
        renderMe(null);
        onLogout();
        loadFiles();
      }).catch(function (error) {
        authStatus.textContent = error.message;
        authForm.hidden = false;
      });
  });

  return loadMe().then(loadFiles);
}
