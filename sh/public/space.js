import { formatBytes } from "./file-display.js";

const space = document.getElementById("sh-space");
let current;

export async function refreshSpace() {
  current?.abort();
  const request = new AbortController();
  current = request;
  try {
    const response = await fetch("/api/space", { cache: "no-store", signal: request.signal });
    if (!response.ok) throw new Error();
    const { available } = await response.json();
    if (!Number.isFinite(available)) throw new Error();
    space.textContent = formatBytes(available) + " free";
  } catch {
    if (!request.signal.aborted) space.textContent = "storage unknown";
  }
}

function refreshIfVisible() {
  if (!document.hidden) refreshSpace();
}

refreshSpace();
setInterval(refreshIfVisible, 30000);
document.addEventListener("visibilitychange", refreshIfVisible);
