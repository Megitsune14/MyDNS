import { spawn, type ChildProcess } from "node:child_process";
import { createSocket, type Socket } from "node:dgram";
import { once } from "node:events";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer, type Server as HttpServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import dnsPacket from "dns-packet";

const root = fileURLToPath(new URL("../../..", import.meta.url));
const binary = process.env.MYDNS_BIN ?? join(root, "target/debug/mydns");

export const PASSWORD = "e2e-password";

const startUpstream = async (): Promise<Socket> => {
  const socket = createSocket("udp4");
  socket.on("message", (message, peer) => {
    const query = dnsPacket.decode(message);
    const response = dnsPacket.encode({
      id: query.id,
      type: "response",
      flags: dnsPacket.RECURSION_DESIRED | dnsPacket.RECURSION_AVAILABLE,
      questions: query.questions,
      answers: query.questions?.map(({ name }) => ({
        name,
        type: "A",
        ttl: 300,
        data: "192.0.2.1",
      })),
    });
    socket.send(response, peer.port, peer.address);
  });
  socket.bind(0, "127.0.0.1");
  await once(socket, "listening");
  return socket;
};

const startLists = async (): Promise<HttpServer> => {
  const lists: Record<string, string> = {
    "/hosts": "0.0.0.0 ads.example\n0.0.0.0 tracker.example\n",
    "/casinos": "*.casino.example\n",
  };
  const server = createServer((request, response) => response.end(lists[request.url ?? ""]));
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return server;
};

export class MyDns {
  url = "";
  dnsPort = 0;
  listsUrl = "";
  private child?: ChildProcess;
  private readonly dataDir = mkdtempSync(join(tmpdir(), "mydns-e2e-"));
  private upstream?: Socket;
  private lists?: HttpServer;

  async start(): Promise<void> {
    this.upstream = await startUpstream();
    this.lists = await startLists();
    const address = this.lists.address();
    if (!address || typeof address === "string") throw new Error("the lists have no port");
    this.listsUrl = `http://127.0.0.1:${address.port}`;
    await this.launch();
    await this.terminate();
    this.useLocalServers(this.upstream);
    await this.launch();
  }

  private useLocalServers(socket: Socket): void {
    const upstream = `127.0.0.1:${socket.address().port}`;
    const database = new DatabaseSync(join(this.dataDir, "mydns.db"));
    database.exec("DELETE FROM blocklist_sources");
    database
      .prepare(
        "INSERT INTO blocklist_sources VALUES ('0123456789abcdef01234567', 'Locale', ?, 1, 'hosts', 'daily', NULL, 'pending', 0)",
      )
      .run(`${this.listsUrl}/hosts`);
    database.prepare("UPDATE settings SET upstreams = ?").run(JSON.stringify([upstream]));
    database.close();
  }

  private async launch(): Promise<void> {
    const child = spawn(binary, {
      cwd: root,
      env: {
        DATA_DIR: this.dataDir,
        HTTP_PORT: "0",
        DNS_PORT: "0",
        DNS_BIND: "127.0.0.1",
        ADMIN_PASSWORD: PASSWORD,
        JWT_SECRET: "e2e",
      },
    });
    this.child = child;
    let logs = "";
    await new Promise<void>((resolve, reject) => {
      child.once("exit", () => reject(new Error(`mydns stopped:\n${logs}`)));
      child.stdout.on("data", (chunk) => {
        logs += chunk;
        if (/http server listening addr=\S+\n/.test(logs)) resolve();
      });
    });
    const port = (name: string) => {
      const match = new RegExp(`${name} server listening addr=\\S+:(\\d+)`).exec(logs);
      if (!match) throw new Error(`no ${name} port in the logs:\n${logs}`);
      return Number(match[1]);
    };
    this.dnsPort = port("dns");
    this.url = `http://127.0.0.1:${port("http")}`;
  }

  private async terminate(): Promise<void> {
    const child = this.child;
    if (child?.exitCode !== null) return;
    child.removeAllListeners("exit");
    child.kill();
    await once(child, "exit");
  }

  async resolve(name: string): Promise<string | undefined> {
    const socket = createSocket("udp4");
    const query = dnsPacket.encode({
      id: 1,
      type: "query",
      flags: dnsPacket.RECURSION_DESIRED,
      questions: [{ name, type: "A" }],
    });
    socket.send(query, this.dnsPort, "127.0.0.1");
    const message = await new Promise<Buffer>((resolve) => {
      socket.once("message", resolve);
    });
    socket.close();
    const answer = dnsPacket.decode(message).answers?.[0];
    return answer?.type === "A" ? answer.data : undefined;
  }

  async stop(): Promise<void> {
    await this.terminate();
    this.upstream?.close();
    this.lists?.close();
    rmSync(this.dataDir, { recursive: true, force: true });
  }
}
