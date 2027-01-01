import { invoke } from "@tauri-apps/api/core";
import type { ProjectFocus } from "../ui/project-settings-store";

export const getProjectWorkProfile = (projectRoot: string) =>
  invoke<ProjectFocus | null>("get_project_work_profile", { projectRoot });

export const saveProjectWorkProfile = (
  projectRoot: string,
  focus: ProjectFocus,
  onlyIfAbsent = false,
) => invoke<void>("save_project_work_profile", { projectRoot, focus, onlyIfAbsent });
