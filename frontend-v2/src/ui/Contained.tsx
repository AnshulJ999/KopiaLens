import { Component, type ReactNode } from "react";

interface Props {
  /** What stands in its place, with the reason and a way to try again. */
  renderFault: (error: Error, retry: () => void) => ReactNode;
  /** What is shown there. Something else is tried afresh. */
  at?: string;
  children: ReactNode;
}
interface State { error: Error | null }

/** Keeps a fault in one part from taking the whole window down. React has no hook for this. */
export class Contained extends Component<Props, State> {
  override state: State = { error: null };

  static getDerivedStateFromError(error: unknown): State {
    return { error: error instanceof Error ? error : new Error(String(error)) };
  }

  override componentDidUpdate(before: Props): void {
    if (this.state.error && before.at !== this.props.at) this.retry();
  }

  retry = (): void => this.setState({ error: null });

  override render(): ReactNode {
    const { error } = this.state;
    return error ? this.props.renderFault(error, this.retry) : this.props.children;
  }
}
