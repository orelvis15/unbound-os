// Package aws está vacío a propósito: ver ../../README.md.
package aws

type Config struct{}

type CredentialsProvider interface{}

func String(s string) *string { return &s }
