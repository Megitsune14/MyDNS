import { Radio, Unplug } from "lucide-react";
import { useLiveStore } from "@/stores/live";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Empty } from "@/components/ui/empty";
import { ActionBadge } from "@/components/queries/ActionBadge";
import { formatDate, formatTime } from "@/lib/utils";

export const QueryFeed = () => {
  const queries = useLiveStore((s) => s.queries);
  const connected = useLiveStore((s) => s.connected);

  return (
    <Card>
      <CardHeader>
        <CardTitle>
          <h2>Flux en direct</h2>
        </CardTitle>
      </CardHeader>
      <CardContent>
        <div className="h-80 divide-y divide-border/60 overflow-y-auto text-sm">
          {queries.length === 0 &&
            (connected ? (
              <Empty icon={Radio} title="En attente de requêtes" className="h-full">
                Elles s’affichent ici dès qu’un appareil utilise MyDNS comme serveur DNS.
              </Empty>
            ) : (
              <Empty icon={Unplug} title="Connexion au flux en direct…" className="h-full" />
            ))}
          {queries.map((q) => (
            <div
              key={q.id}
              className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-1 py-2 sm:grid-cols-[minmax(0,3fr)_6.5rem_minmax(0,1fr)_4.5rem]"
            >
              <span
                className="truncate max-sm:wrap-anywhere max-sm:whitespace-normal"
                title={q.domain}
              >
                {q.domain}
              </span>
              <span className="justify-self-end sm:justify-self-start">
                <ActionBadge action={q.action} />
              </span>
              <span
                className="truncate text-xs text-muted-foreground sm:text-sm"
                title={q.clientIp}
              >
                {q.clientIp}
              </span>
              <time
                dateTime={q.timestamp}
                title={formatDate(q.timestamp)}
                className="text-right text-xs text-muted-foreground sm:text-sm"
              >
                {formatTime(q.timestamp)}
              </time>
            </div>
          ))}
        </div>
      </CardContent>
    </Card>
  );
};
