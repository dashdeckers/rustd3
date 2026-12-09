//! Supertraits that close this module's public traits to outside
//! implementations.

/// Closes [`series::Data`](crate::series::Data).
pub trait Data<'a, X, Y> {}

/// Closes [`series::Coordinate`](crate::series::Coordinate).
pub trait Coordinate {}
