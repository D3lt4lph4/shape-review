//! Where the TLA+ files lie: the models directly in one folder, what they are made of in folders by
//! kind below it, and what only TLC needs in the folder of the runs.

use crate::model::ModelSection;

/// Where a repository keeps its TLA+ files, in this folder and in those below it.
const MODEL_FOLDER: &str = "model/tla/";
/// The folder below it that is not part of any model: the modules TLC starts on, and what it writes.
const RUNS_FOLDER: &str = "runs/";

/// The path from the folder of the models; `None` for a file that is not below it.
fn path_in_model_folder(path: &str) -> Option<&str> {
    path.strip_prefix(MODEL_FOLDER)
}

pub(super) fn is_in_model_folder(path: &str) -> bool {
    path_in_model_folder(path).is_some()
}

/// Whether the file is in the folder of the models itself, where a module can be a model.
pub(super) fn is_directly_in_model_folder(path: &str) -> bool {
    path_in_model_folder(path).is_some_and(|path_below: &str| !path_below.contains('/'))
}

pub(super) fn is_in_runs_folder(path: &str) -> bool {
    path_in_model_folder(path).is_some_and(|path_below: &str| path_below.starts_with(RUNS_FOLDER))
}

/// The section that what stands in a file belongs to.
pub(super) fn section_of(path: &str) -> ModelSection {
    let path_below: &str = path_in_model_folder(path).unwrap_or(path);
    let (folder, file_name): (Option<&str>, &str) = match path_below.rsplit_once('/') {
        Some((folder, file_name)) => (Some(folder), file_name),
        None => (None, path_below),
    };
    ModelSection {
        folder: folder.map(str::to_string),
        file: file_name
            .strip_suffix(".tla")
            .unwrap_or(file_name)
            .to_string(),
    }
}
