use laravel::http::UploadedFile;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::folders::{Change, Folder, FolderError, Folders};

pub(crate) const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
const FILE_TYPES: &str =
    "image/jpeg,image/png,image/webp,image/heic,image/heif,application/pdf,.heic,.heif";

pub(crate) async fn index(folders: Inject<Folders>, request: Request) -> laravel::Result<Response> {
    let saved = request.session()?.get::<String>("upload_saved");
    Ok(upload_page(&folders, saved.as_deref(), None))
}

pub(crate) async fn settings(
    folders: Inject<Folders>,
    request: Request,
) -> laravel::Result<Response> {
    let saved = request.session()?.get::<String>("settings_saved");
    Ok(settings_page(&folders, saved.as_deref(), None, None))
}

#[laravel::input]
#[derive(Serialize)]
struct FolderForm {
    revision: Uuid,
    action: Action,
    index: Option<usize>,
    title: Option<String>,
    path: Option<String>,
}

#[derive(Clone, Copy, Deserialize, Serialize, laravel::Enum)]
#[serde(rename_all = "lowercase")]
enum Action {
    Add,
    Edit,
    Remove,
}

pub(crate) async fn save_settings(
    folders: Inject<Folders>,
    mut request: Request,
) -> laravel::Result<Response> {
    request.load_input().await?;
    let Ok(form) = request.parse::<FolderForm>() else {
        return Ok(
            settings_page(&folders, None, Some("Submit the form again."), None)
                .with_status(StatusCode::UNPROCESSABLE_ENTITY),
        );
    };
    let folder = || Folder {
        title: form.title.as_deref().unwrap_or_default().trim().to_owned(),
        path: form.path.as_deref().unwrap_or_default().trim().to_owned(),
    };
    let change = match (form.action, form.index) {
        (Action::Add, None) => Change::Add(folder()),
        (Action::Edit, Some(index)) => Change::Edit(index, folder()),
        (Action::Remove, Some(index)) => Change::Remove(index),
        _ => {
            return Ok(
                settings_page(&folders, None, Some("Choose a folder to change."), None)
                    .with_status(StatusCode::UNPROCESSABLE_ENTITY),
            );
        }
    };

    let revision = form.revision;
    let service = folders.clone();
    let outcome = tokio::task::spawn_blocking(move || service.change(revision, change))
        .await
        .map_err(|error| laravel::Error::new(StatusCode::INTERNAL_SERVER_ERROR, error))?;
    match outcome {
        Ok(()) => {
            let message = match form.action {
                Action::Add => "Folder added.",
                Action::Edit => "Folder saved.",
                Action::Remove => "Folder removed from File Drop.",
            };
            Ok(Redirect::to("/settings")
                .status(303)
                .with("settings_saved", message)
                .into_response())
        }
        Err(error) => {
            let retry =
                matches!(error, FolderError::Invalid(_) | FolderError::Disk(_)).then_some(&form);
            let status = folder_error_status(&error);
            Ok(settings_page(&folders, None, Some(&error.to_string()), retry).with_status(status))
        }
    }
}

#[laravel::input]
#[validate(anyone)]
struct UploadForm {
    revision: Uuid,
    destination: usize,
    file: UploadedFile,
}

pub(crate) async fn upload(
    folders: Inject<Folders>,
    mut request: Request,
) -> laravel::Result<Response> {
    let json = request.expects_json();
    if let Err(error) = request.load_input().await {
        let message = if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            "Choose one file no larger than 20 MiB."
        } else {
            "File Drop could not read the upload. Choose the file again."
        };
        return Ok(upload_error(&folders, json, error.status(), message));
    }
    let Ok(form) = request.validate::<UploadForm>().await else {
        return Ok(upload_error(
            &folders,
            json,
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose a file and a destination.",
        ));
    };
    if form.file.size() > MAX_FILE_BYTES {
        return Ok(upload_error(
            &folders,
            json,
            StatusCode::PAYLOAD_TOO_LARGE,
            "Choose a file no larger than 20 MiB.",
        ));
    }
    if form.file.size() == 0 {
        return Ok(upload_error(
            &folders,
            json,
            StatusCode::UNPROCESSABLE_ENTITY,
            "That file is empty. Choose another file.",
        ));
    }
    let Some(extension) = detected_extension(&form.file) else {
        return Ok(upload_error(
            &folders,
            json,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Choose a JPEG, PNG, WebP, HEIC/HEIF image, or PDF.",
        ));
    };

    let name = format!("{}-{}.{extension}", laravel::now().date(), Uuid::new_v4());
    let service = folders.clone();
    let filename = name.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        service.save_upload(form.revision, form.destination, form.file.path(), &filename)
    })
    .await
    .map_err(|error| laravel::Error::new(StatusCode::INTERNAL_SERVER_ERROR, error))?;
    let folder = match outcome {
        Ok(folder) => folder,
        Err(error) => {
            let status = folder_error_status(&error);
            return Ok(upload_error(&folders, json, status, &error.to_string()));
        }
    };

    if json {
        return Ok(
            Response::new(Json(json!({ "name": name, "destination": folder.title })))
                .with_status(StatusCode::CREATED),
        );
    }
    Ok(Redirect::to("/")
        .status(303)
        .with("upload_saved", format!("Saved to {}.", folder.title))
        .into_response())
}

fn detected_extension(file: &UploadedFile) -> Option<&'static str> {
    match file.content_type()? {
        "image/jpeg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/webp" => Some("webp"),
        "image/heif" => Some("heif"),
        "application/pdf" => Some("pdf"),
        _ => None,
    }
}

fn upload_error(folders: &Folders, json: bool, status: StatusCode, message: &str) -> Response {
    let response = if json {
        Response::new(Json(json!({ "message": message })))
    } else {
        upload_page(folders, None, Some(message))
    };
    response.with_status(status)
}

fn folder_error_status(error: &FolderError) -> StatusCode {
    match error {
        FolderError::Stale => StatusCode::CONFLICT,
        FolderError::Missing | FolderError::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
        FolderError::Disk(source) => {
            tracing::error!(error = ?source, "could not save to disk");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

fn upload_page(folders: &Folders, saved: Option<&str>, error: Option<&str>) -> Response {
    let snapshot = folders.snapshot();
    let destinations: Vec<_> = snapshot
        .folders()
        .iter()
        .map(|folder| &folder.title)
        .collect();
    Response::new(view(
        "drop::index",
        data! {
            revision => snapshot.revision,
            destinations,
            file_types => FILE_TYPES,
            max_bytes => MAX_FILE_BYTES,
            saved,
            error,
        },
    ))
    .with_header("Cache-Control", "no-store")
}

fn settings_page(
    folders: &Folders,
    saved: Option<&str>,
    error: Option<&str>,
    retry: Option<&FolderForm>,
) -> Response {
    let snapshot = folders.snapshot();
    let roots: Vec<_> = folders
        .roots()
        .iter()
        .map(|root| root.to_string_lossy())
        .collect();
    Response::new(view(
        "drop::settings",
        data! {
            revision => snapshot.revision,
            folders => snapshot.folders(),
            roots,
            saved,
            error,
            retry => retry.filter(|form| form.revision == snapshot.revision),
        },
    ))
    .with_header("Cache-Control", "no-store")
}

pub(crate) fn assets(route: &mut Router) {
    route.get("/assets/{asset}", asset);
    route.get("/sw.js", async || {
        static_asset(
            "text/javascript; charset=utf-8",
            include_bytes!("../public/sw.js"),
        )
        .with_header("Cache-Control", "no-cache")
    });
}

async fn asset(request: Request) -> Response {
    let (content_type, bytes): (&str, &[u8]) = match request.route("asset") {
        Some("app.css") => (
            "text/css; charset=utf-8",
            include_bytes!("../public/app.css"),
        ),
        Some("app.js") => (
            "text/javascript; charset=utf-8",
            include_bytes!("../public/app.js"),
        ),
        Some("icon.svg") => ("image/svg+xml", include_bytes!("../public/icon.svg")),
        Some("icon-192.png") => ("image/png", include_bytes!("../public/icon-192.png")),
        Some("icon-512.png") => ("image/png", include_bytes!("../public/icon-512.png")),
        Some("manifest.webmanifest") => (
            "application/manifest+json",
            include_bytes!("../public/manifest.webmanifest"),
        ),
        _ => return Response::new("Not found").with_status(StatusCode::NOT_FOUND),
    };
    static_asset(content_type, bytes)
}

fn static_asset(content_type: &str, bytes: &'static [u8]) -> Response {
    Response::new(bytes).with_header("Content-Type", content_type)
}
