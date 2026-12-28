# OpenAPI generated from the Rust handlers

The Rust code is the only description of the REST API. `aide` builds an OpenAPI document from the types of the handlers, and `openapi-typescript` turns it into the types of the client in `packages/shared`. We chose `aide` over the more popular `utoipa`, where the answers are declared by hand next to each handler and can differ from what it returns.

`Input::read` in `api/input.rs` both validates a JSON body and gives its schema, so the two cannot differ either.

## Consequences

- After changing a route or a type it uses, run `pnpm api:generate` and commit `openapi.json` and `schema.ts`. A Rust test and `pnpm api:check` fail when they are out of date.
- Register routes with `api_route`, since `route` serves them without documenting them. Take an ID with `Path<ById>`, since `Path<String>` documents nothing.
- `TestApp` checks every exchange of the API tests against the document.
- The WebSocket and `/health` are not documented, but `LiveEvent` is among the schemas so that the frontend gets its type.
- `/api/v1/openapi.json` needs no session: it describes the API and holds no data. There is no Swagger page, to keep the binary small.
- The client passes explicit types to the `request` method of `openapi-fetch`. Its `GET` and `POST` methods accept unknown options and body fields, so a typo would compile.
