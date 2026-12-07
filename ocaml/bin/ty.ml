(* SPEC section 5: types, widening and literals. *)

type ikind = I8 | I16 | I32 | I64 | U8 | U16 | U32 | U64
type fkind = F32 | F64
type hkind = H_file | H_listener | H_conn
type mode = M_let | M_inout | M_sink

(* A struct or enum: its module path ("" for the built-in error enums) and
   name. *)
type tref = { tmod : string; tname : string }

type ty =
  | Int of ikind
  | Float of fkind
  | Bool
  | Array of int64 * ty
  | Slice of ty
  | Opt of ty
  | Struct of tref
  | Enum of tref
  | Handle of hkind
  | Void
  | Lit_int    (* an integer literal that has no type yet *)
  | Lit_float  (* a float literal that has no type yet *)
  | Str_lit    (* a string literal *)
  | Poison     (* after an error: matches everything, reports nothing *)
  | Unknown of string  (* a type name in a signature that is not a type, until its error is reported *)
  | Group of string    (* an operation's result when its operands are wrong: "a number" and so on *)

let all_ints = [ I8; I16; I32; I64; U8; U16; U32; U64 ]

let iname = function
  | I8 -> "i8" | I16 -> "i16" | I32 -> "i32" | I64 -> "i64"
  | U8 -> "u8" | U16 -> "u16" | U32 -> "u32" | U64 -> "u64"

let signed = function I8 | I16 | I32 | I64 -> true | _ -> false
let width = function I8 | U8 -> 8 | I16 | U16 -> 16 | I32 | U32 -> 32 | I64 | U64 -> 64
let fname = function F32 -> "f32" | F64 -> "f64"
let hname = function H_file -> "file" | H_listener -> "listener" | H_conn -> "connection"

let builtin_type_names =
  [ "i8"; "i16"; "i32"; "i64"; "u8"; "u16"; "u32"; "u64"; "f32"; "f64"; "bool"; "str"; "file";
    "listener"; "connection"; "io_error"; "file_error"; "net_error"; "format_error" ]

let error_enums =
  [ ("io_error", [ "broken_pipe"; "no_space"; "io"; "unexpected" ]);
    ("file_error",
      [ "not_found"; "permission_denied"; "already_exists"; "is_directory"; "not_directory"; "no_space";
        "too_many_open"; "bad_path"; "is_link"; "not_regular"; "io"; "unexpected" ]);
    ("net_error",
      [ "address_in_use"; "address_unavailable"; "permission_denied"; "connection_reset"; "timed_out";
        "too_many_open"; "unexpected" ]);
    ("format_error", [ "no_room" ]) ]

let builtin_type = function
  | "i8" -> Some (Int I8) | "i16" -> Some (Int I16) | "i32" -> Some (Int I32) | "i64" -> Some (Int I64)
  | "u8" -> Some (Int U8) | "u16" -> Some (Int U16) | "u32" -> Some (Int U32) | "u64" -> Some (Int U64)
  | "f32" -> Some (Float F32) | "f64" -> Some (Float F64) | "bool" -> Some Bool
  | "file" -> Some (Handle H_file) | "listener" -> Some (Handle H_listener) | "connection" -> Some (Handle H_conn)
  | n when List.mem_assoc n error_enums -> Some (Enum { tmod = ""; tname = n })
  | _ -> None

(* The module whose code is being checked, for showing other modules'
   types by their use name. *)
let current_module = ref "main"

let last_part m = match String.rindex_opt m '.' with Some i -> String.sub m (i + 1) (String.length m - i - 1) | None -> m

let ref_text r = if r.tmod = "" || r.tmod = !current_module then r.tname else last_part r.tmod ^ "." ^ r.tname

(* The type as MotL writes it. *)
let rec bare = function
  | Int k -> iname k
  | Float k -> fname k
  | Bool -> "bool"
  | Array (n, t) -> "array " ^ Int64.to_string n ^ " of " ^ bare t
  | Slice t -> "slice of " ^ bare t
  | Opt Poison -> "none"
  | Opt t -> "optional " ^ bare t
  | Struct r | Enum r -> ref_text r
  | Handle h -> hname h
  | Void -> "nothing"
  | Lit_int -> "a whole number"
  | Lit_float -> "a float"
  | Str_lit -> "a string"
  | Poison -> "?"
  | Unknown n -> n
  | Group g -> g

(* MESSAGES.md section 3: a type in a message. *)
let show = function
  | Group g -> g
  | Lit_int -> "a whole number"
  | Lit_float -> "a float"
  | Str_lit -> "a string"
  | t -> "`" ^ bare t ^ "`"

let is_numeric = function Int _ | Float _ -> true | _ -> false

let is_value_type = function Handle _ -> false | _ -> true

(* Does a type contain a handle anywhere? *)
let rec has_handle = function
  | Handle _ -> true
  | Array (_, t) | Opt t | Slice t -> has_handle t
  | _ -> false

(* SPEC section 5.1: lossless widening (or equality). *)
let widens (from : ty) (to_ : ty) =
  from = to_
  ||
  match (from, to_) with
  | Int a, Int b ->
    (signed a = signed b && width a < width b) || ((not (signed a)) && signed b && width a < width b)
  | Float F32, Float F64 -> true
  | _ -> false

(* An integer literal's value: sign and magnitude (the bits of a u64). *)
type lit = { neg : bool; mag : int64 }

let lit_fits (l : lit) k =
  if l.mag = 0L then true
  else
    let w = width k in
    if signed k then
      let limit = Int64.shift_left 1L (w - 1) in (* 2^(w-1), as unsigned bits *)
      if l.neg then Int64.unsigned_compare l.mag limit <= 0 else Int64.unsigned_compare l.mag limit < 0
    else if l.neg then false
    else w = 64 || Int64.unsigned_compare l.mag (Int64.shift_left 1L w) < 0

let range_text = function
  | Int k ->
    let w = width k in
    if signed k then
      let hi = Int64.sub (Int64.shift_left 1L (w - 1)) 1L in
      Printf.sprintf "%Ld to %Ld" (Int64.neg (Int64.add hi 1L)) hi
    else if w = 64 then "0 to 18446744073709551615"
    else Printf.sprintf "0 to %Ld" (Int64.sub (Int64.shift_left 1L w) 1L)
  | Float F32 -> "finite values up to about 3.4e38"
  | Float F64 -> "finite values up to about 1.8e308"
  | _ -> ""

(* A float literal's text (digits.digits) overflows its type. *)
let float_overflows text k =
  match k with
  | F64 -> float_of_string text = Float.infinity
  | F32 ->
    (* rounds to infinity in binary32 exactly when the value is at least
       2^128 - 2^103; that bound is an integer, so compare the integer part *)
    let int_part = String.sub text 0 (String.index text '.') in
    let threshold = "340282356779733661637539395458142568448" in
    let n = String.length int_part and m = String.length threshold in
    n > m || (n = m && compare int_part threshold >= 0)
