// Package config está vacío a propósito: ver ../README.md.
package config

import (
	"context"

	"github.com/aws/aws-sdk-go-v2/aws"
)

type LoadOptions struct{}

type LoadOptionsFunc func(*LoadOptions) error

func WithCredentialsProvider(aws.CredentialsProvider) LoadOptionsFunc { return nil }

func WithRegion(string) LoadOptionsFunc { return nil }

func LoadDefaultConfig(context.Context, ...LoadOptionsFunc) (aws.Config, error) {
	panic("sqs no disponible")
}
