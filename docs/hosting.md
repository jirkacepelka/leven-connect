# Hosting options

Pairing stays available without an account. A self-hosted household uses the existing hub and invitation flow. Leven Cloud is a proposed hosted household. The clients read the same bundled copy and indicative USD price from `product/connection-plans.json`. This file has no authority over access, payment or provisioning.

## Operator pilot

The staging deployment runs one hub per household. From the repository root, use a unique internal project name and unused local port for each instance.

```sh
LEVEN_HOUSEHOLD=Example LEVEN_ADMIN_PORT=19211 \
  docker compose -p leven-example -f server/compose.managed.yml up -d --build
```

The Compose project owns its own data volume and network. Keep the project identifier stable across upgrades. Do not reuse a previous household's volume. Only an operator should read the bootstrap code in the container log. Use the dashboard on the host's loopback interface to provision test users and issue one-time invitations. Joining uses the existing server flow. Keep the dashboard private. Do not expose its HTTP endpoint directly to the Internet.

`LEVEN_HOSTING=managed` disables the hub's own relay configuration, self-update actions and update polling. The image is updated by the operator. Other settings, including notification retention, remain available. The managed profile bypasses the standalone updater entrypoint. Standard installations default to `self-hosted`.

## Before selling subscriptions

The suggested price of USD 3 per household per month is a planning assumption. No checkout, payment processing, hosted account, automatic provisioning or public service is enabled here.

- Authenticate customers separately. A verified payment event must map to a single subscription and tenant. Process repeated events idempotently and reconcile entitlement state with the provider.
- Provision an isolated hub with storage and resource limits. Deliver its single-use invitation through an authenticated channel. Never put billing credentials in a client or a household hub.
- Provide authenticated HTTPS access, per-tenant authorization, backup and restore, monitoring and a tested upgrade path. Document the shelf's privacy model before onboarding. Server administrators can read shelf files.
- Define grace periods, data export and deletion with customers. On expiry keep direct pairing and self-hosting available. No client-side switch should bypass or grant a paid entitlement.
