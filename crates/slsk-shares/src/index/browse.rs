use slsk_proto::types::SharedFolder;

use super::{IndexedFolder, ShareIndex};

impl ShareIndex {
    /// Every shared folder with its file names, empty folders included, as a
    /// `SharedFileList` reply needs them.
    #[must_use]
    pub fn shared_folders(&self) -> Vec<SharedFolder> {
        self.folders
            .iter()
            .map(|folder| self.shared_folder(folder))
            .collect()
    }

    /// One folder and everything below it, or `None` if we don't share it.
    #[must_use]
    pub fn folder_contents(&self, virtual_folder: &str) -> Option<Vec<SharedFolder>> {
        let prefix = format!("{virtual_folder}\\");
        let contents: Vec<SharedFolder> = self
            .folders
            .iter()
            .filter(|folder| {
                folder.virtual_path == virtual_folder || folder.virtual_path.starts_with(&prefix)
            })
            .map(|folder| self.shared_folder(folder))
            .collect();
        (!contents.is_empty()).then_some(contents)
    }

    fn shared_folder(&self, folder: &IndexedFolder) -> SharedFolder {
        let name_start = folder.virtual_path.len() + 1;
        SharedFolder {
            path: folder.virtual_path.clone(),
            files: (folder.first_file..folder.first_file + folder.file_count)
                .map(|id| self.entry(id, &self.files[id].virtual_path[name_start..]))
                .collect(),
        }
    }
}
