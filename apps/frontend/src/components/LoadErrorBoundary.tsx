import { Component, type ReactNode } from "react";
import { Button } from "@/components/ui/button";

export const LoadError = () => {
  return (
    <div role="alert" className="flex flex-col items-start gap-3">
      <p className="text-muted-foreground">Impossible d’afficher ce contenu.</p>
      <Button variant="outline" onClick={() => window.location.reload()}>
        Recharger la page
      </Button>
    </div>
  );
};

export class LoadErrorBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    return this.state.failed ? <LoadError /> : this.props.children;
  }
}
