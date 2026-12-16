// Package sqs está vacío a propósito: ver ../README.md.
package sqs

import (
	"context"
	"errors"

	"github.com/aws/aws-sdk-go-v2/aws"
	"github.com/aws/aws-sdk-go-v2/service/sqs/types"
)

var errMissing = errors.New("sqs no disponible")

type Options struct{}

type Client struct{}

func NewFromConfig(aws.Config, ...func(*Options)) *Client { return &Client{} }

type ReceiveMessageInput struct {
	QueueUrl                             *string
	MaxNumberOfMessages, WaitTimeSeconds int32
}

type ReceiveMessageOutput struct{ Messages []types.Message }

func (*Client) ReceiveMessage(context.Context, *ReceiveMessageInput, ...func(*Options)) (*ReceiveMessageOutput, error) {
	return nil, errMissing
}

type ListQueuesInput struct{}

type ListQueuesOutput struct{}

func (*Client) ListQueues(context.Context, *ListQueuesInput, ...func(*Options)) (*ListQueuesOutput, error) {
	return nil, errMissing
}

type GetQueueAttributesInput struct{}

type GetQueueAttributesOutput struct{}

func (*Client) GetQueueAttributes(context.Context, *GetQueueAttributesInput, ...func(*Options)) (*GetQueueAttributesOutput, error) {
	return nil, errMissing
}

type DeleteQueueInput struct{}

type DeleteQueueOutput struct{}

func (*Client) DeleteQueue(context.Context, *DeleteQueueInput, ...func(*Options)) (*DeleteQueueOutput, error) {
	return nil, errMissing
}

type CreateQueueInput struct{}

type CreateQueueOutput struct{}

func (*Client) CreateQueue(context.Context, *CreateQueueInput, ...func(*Options)) (*CreateQueueOutput, error) {
	return nil, errMissing
}

type SendMessageInput struct {
	MessageAttributes     map[string]types.MessageAttributeValue
	MessageBody, QueueUrl *string
}

type SendMessageOutput struct{}

func (*Client) SendMessage(context.Context, *SendMessageInput, ...func(*Options)) (*SendMessageOutput, error) {
	return nil, errMissing
}

type DeleteMessageInput struct{}

type DeleteMessageOutput struct{}

func (*Client) DeleteMessage(context.Context, *DeleteMessageInput, ...func(*Options)) (*DeleteMessageOutput, error) {
	return nil, errMissing
}

type GetQueueUrlInput struct{ QueueName *string }

type GetQueueUrlOutput struct{ QueueUrl *string }

func (*Client) GetQueueUrl(context.Context, *GetQueueUrlInput, ...func(*Options)) (*GetQueueUrlOutput, error) {
	return nil, errMissing
}
