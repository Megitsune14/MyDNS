import createClient, {
  type ClientOptions,
  type FetchOptions,
  type Middleware,
  type ParseAs,
} from "openapi-fetch";
import type {
  FilterKeys,
  HttpMethod,
  PathsWithMethod,
  RequiredKeysOf,
} from "openapi-typescript-helpers";
import type { paths } from "./schema.js";

type ParseOption<As extends ParseAs> = As extends "json" ? { parseAs?: As } : { parseAs: As };

type Init<Path extends keyof paths, Method extends HttpMethod, As extends ParseAs> = FetchOptions<
  FilterKeys<paths[Path], Method>
> &
  ParseOption<As>;

type InitArgs<T> = RequiredKeysOf<T> extends never ? [init?: T] : [init: T];

interface Options extends ClientOptions {
  onRequest: NonNullable<Middleware["onRequest"]>;
  toError: (answer: { response: Response; path: string; body: unknown }) => Error;
}

export const createApiClient = ({ onRequest, toError, ...options }: Options) => {
  const client = createClient<paths>(options);
  client.use({ onRequest });

  const call =
    <Method extends HttpMethod>(method: Method) =>
    async <Path extends PathsWithMethod<paths, Method>, As extends ParseAs = "json">(
      path: Path,
      ...init: InitArgs<Init<Path, Method, As>>
    ) => {
      const answer = await client.request<Method, Path, Init<Path, Method, As>>(
        method,
        path,
        ...init,
      );
      if ("error" in answer) throw toError({ response: answer.response, path, body: answer.error });
      return answer.data;
    };

  return { GET: call("get"), POST: call("post"), PATCH: call("patch"), DELETE: call("delete") };
};
