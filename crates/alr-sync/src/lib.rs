//! Sincronização com a versão web (Fase 8, seção 3.7 do plano).
//!
//! O contrato da API fica em `sync-api/` na raiz do repositório (OpenAPI, JSON Schemas e
//! exemplos). Por enquanto este crate só guarda a versão do contrato e os testes que conferem
//! os exemplos contra os schemas; o cliente vem a seguir.

/// Versão do esquema de entidades que este cliente fala (`sync-api/entities.json`), enviada no
/// cabeçalho `ALR-Schema-Version`.
pub const SCHEMA_VERSION: u32 = 1;

/// Versão da API (`/api/sync/v1`).
pub const API_PATH: &str = "/api/sync/v1";
