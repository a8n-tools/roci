//! Authentication middleware for the ROCI server.
//!
//! Provides session-based authentication for the web UI and
//! token-based authentication for the API.

use std::future::{ready, Ready};

use actix_web::{
    dev::{forward_ready, Service, ServiceRequest, ServiceResponse, Transform},
    Error, HttpResponse,
};
use futures::future::LocalBoxFuture;

/// Authentication middleware factory.
///
/// This middleware checks for valid authentication on protected routes.
pub struct AuthMiddleware {
    /// Routes that don't require authentication
    pub exempt_paths: Vec<String>,
}

impl AuthMiddleware {
    /// Create a new auth middleware with default exempt paths.
    pub fn new() -> Self {
        Self {
            exempt_paths: vec![
                "/login".to_string(),
                "/api/v1/health".to_string(),
                "/static".to_string(),
            ],
        }
    }

    /// Add an exempt path that doesn't require authentication.
    pub fn exempt(mut self, path: &str) -> Self {
        self.exempt_paths.push(path.to_string());
        self
    }
}

impl Default for AuthMiddleware {
    fn default() -> Self {
        Self::new()
    }
}

impl<S, B> Transform<S, ServiceRequest> for AuthMiddleware
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error>,
    S::Future: 'static,
    B: 'static,
{
    type Response = ServiceResponse<B>;
    type Error = Error;
    type InitError = ();
    type Transform = AuthMiddlewareService<S>;
    type Future = Ready<Result<Self::Transform, Self::InitError>>;

    fn new_transform(&self, service: S) -> Self::Future {
        ready(Ok(AuthMiddlewareService {
            service,
            exempt_paths: self.exempt_paths.clone(),
        }))
    }
}

/// The actual middleware service.
pub struct AuthMiddlewareService<S> {
    service: S,
    exempt_paths: Vec<String>,
}

impl<S, B> Service<ServiceRequest> for AuthMiddlewareService<S>
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error>,
    S::Future: 'static,
    B: 'static,
{
    type Response = ServiceResponse<B>;
    type Error = Error;
    type Future = LocalBoxFuture<'static, Result<Self::Response, Self::Error>>;

    forward_ready!(service);

    fn call(&self, req: ServiceRequest) -> Self::Future {
        let path = req.path().to_string();

        // Check if path is exempt from authentication
        let is_exempt = self.exempt_paths.iter().any(|p| path.starts_with(p));

        if is_exempt {
            // Path is exempt, proceed without auth check
            let fut = self.service.call(req);
            return Box::pin(async move { fut.await });
        }

        // TODO: Implement actual session/token validation
        // For now, pass through all requests
        let fut = self.service.call(req);
        Box::pin(async move { fut.await })
    }
}

/// Redirect response for unauthenticated requests.
#[allow(dead_code)]
fn redirect_to_login<B>() -> HttpResponse<B>
where
    B: Default,
{
    HttpResponse::Found()
        .insert_header(("Location", "/login"))
        .finish()
        .map_into_boxed_body()
        .map_body(|_, _| B::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auth_middleware_creation() {
        let middleware = AuthMiddleware::new();
        assert!(middleware.exempt_paths.contains(&"/login".to_string()));
        assert!(middleware.exempt_paths.contains(&"/api/v1/health".to_string()));
    }

    #[test]
    fn test_auth_middleware_exempt() {
        let middleware = AuthMiddleware::new().exempt("/public");
        assert!(middleware.exempt_paths.contains(&"/public".to_string()));
    }
}
