import { useRef, useState } from "react";
import type { BlocklistSource, SyncStatus } from "@mydns/shared";
import { useMutation } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Plus, ShieldOff, Trash2, TriangleAlert } from "lucide-react";
import { DangerDialog } from "@/components/DangerDialog";
import { LoadError } from "@/components/LoadErrorBoundary";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Empty } from "@/components/ui/empty";
import { SkeletonRows } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import { deleteBlocklistSourceMutation, updateBlocklistSourceMutation } from "@/api/blocklists";
import { cn, formatCount, splitSourceUrl } from "@/lib/utils";

const SYNC_STATUS = {
  ok: { variant: "soft", label: "À jour" },
  error: { variant: "danger", label: "Échec" },
  pending: { variant: "outline", label: "En attente" },
} as const satisfies Record<SyncStatus, { variant: string; label: string }>;

const ROW_HEIGHT = 103;

const SourceUrl = ({ url }: { url: string }) => {
  const { folder, file } = splitSourceUrl(url);
  return (
    <p dir="ltr" className="flex text-xs text-muted-foreground" title={folder + file}>
      <span className="truncate">{folder}</span>
      <span className="max-w-full shrink-0 truncate">{file}</span>
    </p>
  );
};

const DeleteSourceButton = ({ source }: { source: BlocklistSource }) => {
  const [open, setOpen] = useState(false);
  const deleteSource = useMutation(deleteBlocklistSourceMutation);

  return (
    <DangerDialog
      open={open}
      onOpenChange={setOpen}
      trigger={
        <Button variant="ghost" size="icon" aria-label={`Supprimer la liste ${source.name}`}>
          <Trash2 className="size-4 text-destructive" />
        </Button>
      }
      title={"Supprimer la liste\u00a0?"}
      acceptLabel="Supprimer"
      declineLabel="Annuler"
      onAccept={() => deleteSource.mutate(source._id, { onSuccess: () => setOpen(false) })}
      pending={deleteSource.isPending}
    >
      La liste <span className="wrap-anywhere text-bright">{source.name}</span> ne bloquera plus
      aucun domaine.
    </DangerDialog>
  );
};

const SourceRow = ({ source }: { source: BlocklistSource }) => {
  const toggleSource = useMutation(updateBlocklistSourceMutation);

  return (
    <div className="flex items-center justify-between gap-4 py-4">
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <span className="line-clamp-2 min-w-0 font-medium wrap-anywhere" title={source.name}>
            {source.name}
          </span>
          <Badge variant={SYNC_STATUS[source.lastSyncStatus].variant} className="shrink-0">
            {source.lastSyncStatus === "error" && <TriangleAlert />}
            {SYNC_STATUS[source.lastSyncStatus].label}
          </Badge>
        </div>
        <SourceUrl url={source.url} />
        <p className="text-xs text-muted-foreground">
          {source.format} · {formatCount(source.entryCount, "entrée", "entrées")}
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-3">
        <Switch
          aria-label={`Activer la liste ${source.name}`}
          checked={source.enabled}
          onCheckedChange={(enabled) => toggleSource.mutate({ id: source._id, enabled })}
        />
        <DeleteSourceButton source={source} />
      </div>
    </div>
  );
};

interface SourceListProps {
  sources: BlocklistSource[] | undefined;
  failed: boolean;
  onAdd: () => void;
}

export const SourceList = ({ sources, failed, onAdd }: SourceListProps) => {
  "use no memo";

  const scrollRef = useRef<HTMLDivElement>(null);
  const items = sources ?? [];
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    getItemKey: (index) => items[index]._id,
    estimateSize: () => ROW_HEIGHT,
    overscan: 5,
  });

  return (
    <div
      ref={scrollRef}
      className="-mx-1 max-h-[70svh] overflow-y-auto px-1 md:max-h-none md:min-h-0 md:flex-1"
    >
      {!sources &&
        (failed ? (
          <LoadError />
        ) : (
          <SkeletonRows count={2} className="h-[103px] border-b border-border/60" />
        ))}
      {sources?.length === 0 && (
        <Empty
          icon={ShieldOff}
          title="Aucune liste de blocage"
          className="h-full"
          action={
            <Button variant="outline" onClick={onAdd}>
              <Plus /> Ajouter une liste
            </Button>
          }
        >
          Ajoutez une liste pour bloquer les publicités et les traqueurs.
        </Empty>
      )}
      <ul className="relative" style={{ height: virtualizer.getTotalSize() }}>
        {virtualizer.getVirtualItems().map((row) => (
          <li
            key={row.key}
            ref={virtualizer.measureElement}
            data-index={row.index}
            className={cn(
              "absolute top-0 left-0 w-full border-b border-border/60 transition-transform duration-200 ease-out motion-reduce:transition-none",
              row.index === items.length - 1 && "border-transparent",
            )}
            style={{ transform: `translateY(${row.start}px)` }}
          >
            <SourceRow source={items[row.index]} />
          </li>
        ))}
      </ul>
    </div>
  );
};
