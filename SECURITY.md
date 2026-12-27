# Security Policy

This document outlines the security policy for **RustShare**, a self-hosted file-sharing and sync platform.

## Supported Versions

RustShare is pre-1.0. Supported-version details are being maintained with the release policy; consult current release notes for status.

## Reporting a Vulnerability

Verified vulnerability reporting instructions and a reporting channel are not currently published. Response timelines are not established.

## Security-Related Configuration

When deploying RustShare, please observe the following security practices:

- Run `scripts/pre-flight.sh` before deployment to generate secrets; follow the [production secret guidance](docs/DEPLOYMENT.md#required-production-secrets).
- Never use the default values from `.env.example` in production; see the [production deployment checklist](docs/DEPLOYMENT.md#production-deployment-checklist).
- Configure TLS using the [deployment TLS guidance](docs/DEPLOYMENT.md#required-external-tls-termination).
- Follow the [production secret and TLS deployment guidance](docs/DEPLOYMENT.md#required-production-secrets).
- Keep dependencies updated via Dependabot.
- Monitor [RustSec](https://rustsec.org/) advisories for security issues in Rust dependencies.

## Scope

The following are **in scope** for security reports:

- Backend server
- Frontend application
- Desktop client
- Docker images
- Deployment scripts

The following are **out of scope**:

- Third-party infrastructure misconfiguration (unless it results from a documented RustShare default)
