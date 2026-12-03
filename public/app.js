const form = document.querySelector("#upload");

if (form) {
  const fileInput = document.querySelector("#file");
  const camera = document.querySelector("#camera");
  const takePhoto = document.querySelector("#take-photo");
  const chooseFile = document.querySelector("#choose-file");
  const fileFallback = document.querySelector("#file-fallback");
  const selection = document.querySelector("#selection");
  const filename = document.querySelector("#filename");
  const preview = document.querySelector("#preview");
  const review = document.querySelector("#review");
  const destinations = Array.from(form.querySelectorAll("button[name=destination]"));
  const controls = [takePhoto, chooseFile, ...destinations];
  const status = document.querySelector("#upload-status");
  const maxBytes = Number(form.dataset.maxBytes);
  let file;
  let previewUrl;
  let sending = false;
  let picker = takePhoto;

  function announce(message, error = false) {
    status.classList.toggle("error", error);
    status.textContent = message;
  }

  function selectFile(nextFile) {
    file = nextFile;
    selection.hidden = !file;
    review.hidden = !file;
    filename.textContent = file?.name ?? "";

    if (previewUrl) URL.revokeObjectURL(previewUrl);
    preview.removeAttribute("src");
    preview.hidden = true;
    previewUrl = file && ["image/jpeg", "image/png", "image/webp"].includes(file.type)
      ? URL.createObjectURL(file)
      : undefined;
    if (previewUrl) preview.src = previewUrl;
  }

  function pick(input, otherInput) {
    const picked = input.files[0];
    if (!picked) return;
    otherInput.value = "";
    announce("");
    if (!picked.size || picked.size > maxBytes) {
      input.value = "";
      selectFile(undefined);
      announce(picked.size ? "Choose a file no larger than 20 MiB." : "That file is empty. Choose another file.", true);
      return;
    }
    selectFile(picked);
    destinations[0].focus();
  }

  preview.addEventListener("load", () => { preview.hidden = false; });
  takePhoto.addEventListener("click", () => {
    picker = takePhoto;
    camera.click();
  });
  chooseFile.addEventListener("click", () => {
    picker = chooseFile;
    fileInput.click();
  });
  fileInput.addEventListener("change", () => pick(fileInput, camera));
  camera.addEventListener("change", () => pick(camera, fileInput));
  takePhoto.hidden = false;
  chooseFile.hidden = false;
  fileFallback.hidden = true;
  fileInput.required = false;
  selectFile(fileInput.files[0]);

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const button = event.submitter;
    if (sending || !file || !button) return;

    const body = new FormData(form, button);
    body.set("file", file);
    const feedback = button.querySelector("span");
    sending = true;
    feedback.textContent = "Sending…";
    announce("");
    for (const control of controls) control.disabled = true;

    try {
      const response = await fetch(form.action, {
        method: "POST",
        headers: { Accept: "application/json" },
        body,
      });
      const result = await response.json().catch(() => null);
      if (response.status === 409) {
        throw new Error("The folder list changed. Reload File Drop, then pick the file again.");
      }
      if (response.status === 419) {
        throw new Error("This page expired. Reload File Drop and try again.");
      }
      if (!response.ok || !result?.destination) {
        throw new Error(result?.message || "File Drop could not save the file. Try again.");
      }
      form.reset();
      camera.value = "";
      selectFile(undefined);
      announce(`Saved to ${result.destination}.`);
    } catch (error) {
      const message = error instanceof TypeError
        ? "Could not reach your server. Check your connection and try again."
        : error.message;
      announce(message, true);
    } finally {
      for (const control of controls) control.disabled = false;
      feedback.textContent = "→";
      sending = false;
      if (file) button.focus();
      else picker.focus();
    }
  });
}

if ("serviceWorker" in navigator) {
  navigator.serviceWorker.register("/sw.js").catch((error) => {
    console.warn("File Drop could not register its offline page:", error);
  });
}
