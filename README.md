# axum-enum-response

Easily create axum::http::Response's from Enums!

Works with axum 0.7 and 0.8. MSRV: 1.71

## Example Usage
```rust
#[derive(axum_enum_response::EnumIntoResponse)]
enum ErrorResponse {
	#[status_code(UNAUTHORIZED)]
	Unauthorized, // 401, empty body
	#[status_code(OK)]
	#[body("hello" => "world")]
	Ok, // 200, body = {"hello": "world"}
	#[status_code(403)]
	#[body("mew")]
	Forbidden, // 403, body = {"error": "mew"}
	#[status_code(BAD_REQUEST)]
	NotUtf8(#[from] std::string::FromUtf8Error), // 400, body = {"error": FromUtf8Error::to_string()}
	#[status_code(INTERNAL_SERVER_ERROR)]
	#[body("something went wrong")]
	#[log]
	Io(#[from] std::io::Error), // 500, body = {"error": "something went wrong"}
	#[status_code(INTERNAL_SERVER_ERROR)]
	InternalServerError(#[key("awwa")] String), // 500, body = {"awwa": STRING}
}
```

`#[from]` shows the text of the error to whoever made the request. For errors that aren't meant for them, such as those of a
database, add a `#[body]`: it replaces the text. `#[log]` tells you instead, with `tracing::error!` and the `Debug` output of the
field. It needs `tracing` in your own dependencies.

You can also use any struct that implements `serde::Serialize` as a field like this:
```rust
#[derive(serde::Serialize)]
struct SomeData {
	meow: String,
}

#[derive(axum_enum_response::EnumIntoResponse)]
enum ErrorResponse {
	#[status_code(BAD_REQUEST)]
	BadRequest(SomeData), // 400, body = {"meow": STRING}
}
```

## Where it lives

The main repository is [vcs.peoni.es/puppy/axum-enum-response](https://vcs.peoni.es/puppy/axum-enum-response), and
[github.com/lillianrubyrose/axum-enum-response](https://github.com/lillianrubyrose/axum-enum-response) is a mirror of it. Found a bug, or want something?
[Open an issue on GitHub](https://github.com/lillianrubyrose/axum-enum-response/issues).
