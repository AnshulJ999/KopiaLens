import type { Repo } from "@/data/app";
import { later } from "@/ui/later";
import { showPanel } from "@/ui/panel/open";

const windows = () => import("./Repository");
const AddRepository = later(() => windows().then((m) => ({ default: m.AddRepository })));
const EditRepository = later(() => windows().then((m) => ({ default: m.EditRepository })));
const MoveConnection = later(() => windows().then((m) => ({ default: m.MoveConnection })));
const RemoveRepository = later(() => windows().then((m) => ({ default: m.RemoveRepository })));

export const showAddRepository = (): void => showPanel((close) => <AddRepository onClose={close} />);
export const showEditRepository = (repo: Repo): void => showPanel((close) => <EditRepository repo={repo} onClose={close} />);
export const showMoveConnection = (repo: Repo): void => showPanel((close) => <MoveConnection repo={repo} onClose={close} />);
export const showRemoveRepository = (repo: Repo): void => showPanel((close) => <RemoveRepository repo={repo} onClose={close} />);
