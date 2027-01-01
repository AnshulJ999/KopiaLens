import { mergeProps } from "@base-ui/react/merge-props";
import { Link } from "@tanstack/react-router";
import type { ComponentProps, ReactNode } from "react";
import { pointing } from "./pointed";
import { useViews, viewKey } from "./views";

interface Props extends Omit<ComponentProps<"a">, "href" | "children"> {
  repo: string;
  tab: string;
  children: ReactNode;
}

/** Leads to a tab as it was left. The open one carries `data-status="active"`. */
export function TabLink({ repo, tab, ...rest }: Props) {
  const view = useViews((all) => all[viewKey(repo, tab)]);
  return <Link {...mergeProps<"a">(pointing({ repo, tab }), rest)} to="/$repo/$tab" params={{ repo, tab }} search={view ?? {}} activeOptions={{ includeSearch: false }} />;
}
