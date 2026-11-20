# LGateway API

## Authentication

### get `/login`

Provides the login template to get a JWT so there's at least some kind of authentication getting into the gateway.

#### `/login` Outputs

`templates/login.html`

### post `/login/process`

Does just what you think... processes the data provided by the user to log in

#### `/login/process` Inputs

```rust
pub struct PostLoginProcess {
    pub username: String,
    pub password: String,
}
```

#### `/login/process` Outputs

`templates/index.html`

### post `/password/change`

Does the changing of the password

## Gather Information

### post `/scope/{name}/head`

Retrieves the current head for the selected scope

#### `/scope/{name}/head` Inputs

```rust
pub struct PostScopeHead {
    pub jwt: String,
    pub scope: String,
    pub as_key: Option<String>,
}
```

#### `/scope/{name}/head` Outputs

```rust
pub struct PostScopeHeadResponse {
    pub head: Option<String>,
    pub status: u8,
}
```

##### Status Codes for `PostScopeHeadResponse`

- 0: Success (head is accurate)
- 1: Usher doesn't have a scope named `scope`
- 2: Unknown

### post `/scope/{name}`

Gets all the R⬢ in the scope. Basically just submits a `request:rhex` with the `identifiers`.

#### `/scope/{name}` Inputs

```rust
pub struct PostScope {
    pub jwt: String,
    pub scope: String,
    pub identifiers: Vec<String>,
    pub as_key: Option<String>
}
```

#### `/scope/{name}` Outputs

```rust
pub struct PostScopeResponse {
    rhex: Vec<Rhex>,
    response: String,
}
```

### post `/template`

Returns the template for the `record_type` that matches version `version`.

#### `/template` Inputs

```rust
pub struct PostTemplate {
    pub jwt: String,
    pub record_type: String,
    pub version: u16,
    pub scope: String,
}
```

#### `/template` Outputs

```rust
pub struct GetTemplateResponse {
    pub html: String
}
```

## Submit Data

### post `/append`

Takes the request and runs a full cycle on the R⬢ (signing as author, submitting for usher and quorum signatures, and final submission).

Each light represents a stage:

- 0: Awaiting
- 1: Author signed successfully
- 2: Usher signed successfully
- 3: (yellow) - Acquiring quorum/observer / (green) - Quorum met
- 4: Final submission successful

#### `/append` Inputs

```rust
pub struct PostAppend {
    pub jwt: String,
    pub input: WebRhexIntent,
    pub request_type: u8,
}

pub struct WebRhexIntent {
    pub prev: String,
    pub scope: String,
    pub author: String,
    pub usher: String,
    pub schema: String,
    pub rt: String,
    pub data_hash: String
}
```

#### `/append` Outputs

```rust
pub struct PostAppendResponse {
    pub action: u8,
    pub status: u8
}

pub struct WebRhex {
    pub intent: WebRhexIntent,
    pub context: Option<WebRhexContext>,
    pub sigs: Vec<WebRhexSignature>,
    pub data: Vec<u8>,
}

pub struct WebRhexIntent {
    pub prev: String,
    pub scope: String,
    pub author: String,
    pub usher: String,
    pub schema: String,
    pub rt: String,
    pub data_hash: String
}

pub struct WebRhexContext {
    pub at: u64,
    pub s: Option<(String, String)>
}

pub struct WebRhexSignature {
    pub key: WebAgileKey,
    pub sig: String,
    pub t: String // "author", "usher", "quorum", "observer"
}
```
