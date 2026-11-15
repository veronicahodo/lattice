#!/bin/bash

CONFIG="$1"
OUTPUT="$2"
EXEC_PATH="$3"
KEY="$4"

$EXEC_PATH/rhex-craft build --scope "" --author $KEY --usher $KEY --rt "request:rhex" --get-head $OUTPUT
$EXEC_PATH/rhex-craft submit --rhex $OUTPUT -a $KEY -r submit