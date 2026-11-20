# Cryptophysics

## Foreword

## Table of Contents

- [Cryptophysics](#cryptophysics)
  - [Foreword](#foreword)
  - [Table of Contents](#table-of-contents)
  - [Section 1: The Theory Behind](#section-1-the-theory-behind)
    - [1.1 Why Are We Even Here?](#11-why-are-we-even-here)
    - [1.2 Treating Data Like Physics](#12-treating-data-like-physics)
    - [1.3 Cryptophysics vs. Others](#13-cryptophysics-vs-others)
    - [1.4 Why Reset The Clock?](#14-why-reset-the-clock)
    - [1.5 New Terminology](#15-new-terminology)
      - [1.5.1 Usher](#151-usher)
      - [1.5.2 R⬢ (Rhex)](#152-r-rhex)
      - [1.5.3 Scope](#153-scope)
      - [1.5.4 Author](#154-author)
      - [1.5.5 Intent](#155-intent)
    - [1.6 What to Expect Next?](#16-what-to-expect-next)
  - [Section 2: Record Structure of the R⬢](#section-2-record-structure-of-the-r)
    - [2.1 Why These Fields?](#21-why-these-fields)
    - [2.2 The Chain: `prev` Explained](#22-the-chain-prev-explained)
    - [2.3 How Scopes Work](#23-how-scopes-work)
    - [2.4 Nonce and it's Importance](#24-nonce-and-its-importance)
    - [2.5 Who Is The Author?](#25-who-is-the-author)
    - [2.6 Ushers and the Gateway to the Lattice](#26-ushers-and-the-gateway-to-the-lattice)
    - [2.7 Intro to Schema](#27-intro-to-schema)
    - [2.8 Record Type: What Brings The Lattice Alive](#28-record-type-what-brings-the-lattice-alive)
    - [2.9 Data Hashes Keep Us Safe](#29-data-hashes-keep-us-safe)
    - [2.10 Signatures and Who Means What](#210-signatures-and-who-means-what)
  - [Section 3: Scopes For Everything](#section-3-scopes-for-everything)
    - [3.1 The Root Scope](#31-the-root-scope)
    - [3.2 Policies Shape The Lattice](#32-policies-shape-the-lattice)
    - [3.3 Record Types Dictate Action](#33-record-types-dictate-action)
    - [3.4 Replication Breeds Survival](#34-replication-breeds-survival)
    - [3.5 Lenses Across Data](#35-lenses-across-data)

## Section 1: The Theory Behind

### 1.1 Why Are We Even Here?

That's the proverbial question, isn't it? Why are we even here? I don't mean to answer this existentially but like, if we do... 🤷🏻‍♀️

At some point in my life I got obsessed with data structures. I spent a good chuck of it thinking about the _ultimate data record_. What that was in my mind went through a lot of iterations. Simple lists, linked parent/child relationships, and finally 4D undulating shapes.

But how did you keep those shapes when no one was looking? In the modern era of computing data is frighteningly ephemeral.

### 1.2 Treating Data Like Physics

It kinda feels odd to even start here. I really felt like someone else's work should have showed up here, but I can't seem to find any. I of course welcome any insight into previous works in this field.

Somewhere along the line we decided data should be divorced from the physics that caused it into being. While that makes for some abstracts and maths to work, it's forgetting a whole slew of metadata that exists in relation to any give piece of data.

Time is the eternal equalizer. Everything begins (or coleuses) and ends (or is dispersed) within the index of time. There's a clear before, during, and after of information. It then leads one to think of data less like a line in a database and more like a traversal across a manifold.

### 1.3 Cryptophysics vs. Others

Cryptophysics main field of concern is addressable time. Once you create a coordinate for data to exist in spacetime itself, you begin to plot its world line. This world line is not necessarily spawned from nothing-ness, but rather a funneling of states into one new state. Data is rarely unique and new, but rather a state change OR duplication across silos. The pain comes from moving across silos, because not only are you subject to their data schema, but you are entrusting them to hold it safe, which historically has not been a great experience.

So then what happens when you start to chain these events of value changing into a hash linked ledger indexed by time and "location"? You start growing these spires of data, that not only do we get a current value from, but also the lineage. No more is the "well, what happened on the update before last?". Living in the world of erasure starts to fade, leaving way for pristine history of data.

This is what Git brought us. It was the ability to traverse data across spacetime, but it unfortunately got funneled into a silo of it's own in GitHub. But what if the same principle worked across all data types, across personal data stores, and across the net? Once every device is a replication node for these chains of information, you build a mesh in a minimal amount of nodes to preserve global data.

You don't have to rely on an authoritarian response because the mirrors can't be reversed and changed because the mirror holds none of the access keys, they are just simply a copy of the data. So authoritarian nodes can go offline, and still leave the data accessible, just out of the generosity of "neighbors"

### 1.4 Why Reset The Clock?

This is arguably the weakest part of the science. I would like a better answer but this is a specific question... how do we divorce ourselves from the garbage time system that is our current civil time?

While we have assumed the best way to tell time is with cesium atoms marching ever forward, Cryptophyics looks at it differently. Time needs to be a reference we can all observe with minimal equipment, with some error tolerance.

For all it's flaws, sidereal days actually fits the answer the best, I believe. Will there be a couple milliseconds of dilation over a century? Yes. Does that affect our lazy method of gossiping records? Not in the slightest. If you are requiring millisecond accuracy from R⬢ in the Temporal Lattice, you are using the Lattice wrong as this is never how it was intended.

Now that we have our base unit, the sidereal day, to further divorce the language we will call a "Turn". The Turn will then be divided evenly by "Marks" (1/1,000th of a Turn), "Sub Marks" (1/1,000,000th of a Turn), and "Micro Marks" (1/1,000,000,000th of a Turn). This creates a "metric time" that works better for cryptography and computers. No more leap seconds, no more time zones. Just from zero, counting forward as a monotonic integer, the Micro Marks, from genesis.

So when is genesis? Genesis was cast at `<Fill In Here>`, at `lat`,`long` which puts it roughly at `interstellar location`. This is when the first R⬢ was created for the rest of the world to anchor on to through scopes.

### 1.5 New Terminology

#### 1.5.1 Usher

This is the name of the software that runs as an entry node to the Temporal Lattice. It uses the Iroh network to route communication from one node to another through TCP QUIC connections. Each node has a key (currently ed25519) that it both uses to author/approve records, and also for communication.

#### 1.5.2 R⬢ (Rhex)

This is the universal point on the Temporal Lattice. It contains all the necessary fields to create an existence of data in a recordable spacetime with lineage. It contains the author's signature, the receiving Usher's signature, and any quorum and/or observer signatures.

#### 1.5.3 Scope

The failure of blockchain after the last I don't even know years has always been global consensus. It's just not practical, and it's not how any other systems really work. Instead, we rely on entities that are local to the observation/creation of the data, trusting that if all the entities agree, the data is at least their declaration at a time known to ourselves. If the time drifts outside a window, or signatures don't exist within a delta, we can immediately reject. Ushers known to authorize things outside approved policy instantly become black flags across the Lattice.

It is then the Scope string that provides this locality. Each scope is in a root.node.leaf format, allowing `a` through `z`, `0` through `9` and `-` in the namespace. So a schema scope might be `schema.request.policy`. Only nodes that handle schema of that category even care about handling inbound information. Consensus starts small, and then mirrors replicate it to prevent Usher collusion to back up and fork off a history. It is assumed once you state it in your scope, you have no idea how many copies out there exist, so changing it by backing up and branching is immediately catastrophic in most cases.

#### 1.5.4 Author

The Author is the creator of the `Intent`, which is an object that contains values that create the chain through spacetime. An Intent can have one or more authors, each one signing over the same Intent, creating their own unique signature. Each one of the Authors' signatures is a part of the Usher's signature across them all, as well as across the current time and optional spacial data.

For Intents with multiple Authors, each Author must have been granted with a specific key assignment in the scope itself.

#### 1.5.5 Intent

The Intent is the part of the R⬢ that creates the action.

It consists of a `prev` value, which if it's not the genesis of a scope, is a Blake3 hash of the previous record in the chain. This prevents the breakage of the chain.

Both the Author (pick one if there are multiple) and Usher keys exist in the Intent to provide who exactly talked to what and gives a clear finger to point in either direction, with malicious Intents resolving to the Author(s) and abusive submissions resolving to a specific Usher.

Schema is provided as a URI to the definition, should there be one. Schemas are highly encouraged because they allow for the use of "Intelligent Discovery" of lenses over the data, which immediately allows alternative output for those in need.

Record Type, or `rt` is the string definition of the record in the scope. It shows itself as a typical `noun:verb` style entry, but is not limited to that specifically. This is what triggers certain computation, or causes changes to the scope's metrics, such as `key:grant` or `usher:assign`.

Data Hash is presented here as a double Blake3 hash. Why double? To make it a pain in the ass to replicate the data when it becomes ejected (see RhexData types). This is so we can show that the Author intended on the data matching this hash, even after the data has been flagged as harmful by a national registry or any other type of black list service.

### 1.6 What to Expect Next?

## Section 2: Record Structure of the R⬢

### 2.1 Why These Fields?

### 2.2 The Chain: `prev` Explained

### 2.3 How Scopes Work

### 2.4 Nonce and it's Importance

### 2.5 Who Is The Author?

### 2.6 Ushers and the Gateway to the Lattice

### 2.7 Intro to Schema

### 2.8 Record Type: What Brings The Lattice Alive

### 2.9 Data Hashes Keep Us Safe

### 2.10 Signatures and Who Means What

## Section 3: Scopes For Everything

### 3.1 The Root Scope

### 3.2 Policies Shape The Lattice

### 3.3 Record Types Dictate Action

### 3.4 Replication Breeds Survival

### 3.5 Lenses Across Data
