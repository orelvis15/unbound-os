// Package anet no enumera las interfaces de red: ver ../README.md.
package anet

import "net"

func Interfaces() ([]net.Interface, error) { return nil, nil }

func InterfaceAddrs() ([]net.Addr, error) { return nil, nil }

func InterfaceAddrsByInterface(*net.Interface) ([]net.Addr, error) { return nil, nil }

func SetAndroidVersion(uint) {}
