import { useState } from "react";
import { useTranslation } from "react-i18next";
import { TaskList, TASKS } from "@/screens/tasks/Tasks";
import { showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";

/** The tasks over whatever is open, for a look that shouldn't lead away from it. */
function TasksWindow({ repo, onClose }: { repo: string; onClose: () => void }) {
  const { t } = useTranslation("shell");
  const [view, setView] = useState(TASKS);
  return (
    <Panel id="tasks" size="page" tall title={t("tabs.tasks")} onClose={onClose}>
      <div className="h-full p-3"><TaskList named repo={repo} view={view} change={(part) => setView((now) => ({ ...now, ...part }))} /></div>
    </Panel>
  );
}

export const showTasks = (repo: string): void => showPanel((close) => <TasksWindow repo={repo} onClose={close} />);
