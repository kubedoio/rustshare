# Docker Resource Cleanup Safety

Qualification and pilot hosts may contain unrelated Compose projects and
persistent data. A project name or container-name prefix alone does not prove
ownership.

## Before any destructive cleanup

1. Identify the approved deployment boundary and exact Compose project name.
2. Inventory containers, volumes, and networks by the Docker Compose project
   label. Inspect each returned resource ID and verify its ownership labels.
3. Inspect container mounts and volume names. Determine whether each volume
   contains retained state and confirm a verified backup before deleting it.
4. Record the resource IDs and the approved action. Recheck the same IDs and
   labels immediately before removal.
5. Use a command scoped to the exact project and Compose files. Stop if any
   resource has missing or conflicting ownership metadata.

Never run `docker system prune`, `docker volume prune`, unscoped `docker rm`,
unscoped network removal, or a Compose teardown against a project that has not
passed this inventory. Do not select or delete resources from a name prefix,
image, age, or assumption that qualification data is disposable. Ordinary
`docker compose down` preserves volumes; adding `-v` deletes project volumes
and requires explicit approval for that exact project.

The deployment and qualification scripts use
`scripts/docker-project-safety.sh` to refuse pre-existing project resources and
to recheck resource identities and project labels before teardown. If
verification or teardown fails, leave the resources in place for inspection;
do not broaden cleanup to make the script pass.

For a suspected accidental deletion, preserve Docker daemon and command
execution records, identify the affected workload, inspect candidate backups
read-only, and record unknowns. Do not claim data was disposable or recovered
without independent verification.
